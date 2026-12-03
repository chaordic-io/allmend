// SPDX-License-Identifier: AGPL-3.0-or-later
//! Templates and bookmarks in the session's shapes (R-3.10.39, R-3.3.99;
//! docs/proposals/notes-round.md §3.1, §3.5): the template notes, a template's text for "Insert
//! template", a note or tasks made from one, the daily template, and the bookmarks note's list
//! and edits. The text is made by [`crate::format::template`] and [`crate::ops`]; nothing here
//! assembles markdown.

use super::api::{ApplyResult, Bookmark, Bookmarks, LinkQuery, LinkTo, NoteSummary};
use super::{ApiError, Session};
use crate::format::template::{
    Expanded, TemplateVars, expand_template, template_body, template_tasks,
};

use crate::history::Actor;
use crate::index::{LinkRef, LinkTarget, is_template_in};
use crate::model::Link;
use crate::model::fold::fold;
use crate::ops::{self, FileChange, Target};
use crate::paths::VaultPath;
use crate::vault::starter::{
    is_starter_daily_note, missing_starters, starter_paths, starter_set, templates_folder_as_spelt,
};

impl Session {
    /// The template notes (R-3.10.39): every note in the templates folder (R-3.1.75), by title
    /// (folded), then path.
    #[must_use]
    pub fn templates(&self) -> Vec<NoteSummary> {
        let mut out: Vec<NoteSummary> = self
            .notes
            .values()
            .filter(|n| self.index.is_template(&n.path))
            .map(|n| NoteSummary {
                vault: self.id.clone(),
                path: n.path.clone(),
                title: n.title.clone(),
            })
            .collect();
        out.sort_by(|a, b| {
            fold(&a.title)
                .cmp(&fold(&b.title))
                .then_with(|| a.path.cmp(&b.path))
        });
        out
    }

    /// The values a template's variables take now (R-3.1.76): `title`, today and the time as
    /// the session sees them (the viewer's zone, R-3.1.62).
    fn template_vars(&self, title: &str, date: Option<jiff::civil::Date>) -> TemplateVars {
        let now = self.now();
        TemplateVars {
            title: title.to_owned(),
            date: date.unwrap_or_else(|| now.date()),
            time: now.time(),
        }
    }

    /// A template's text as last read.
    ///
    /// # Errors
    /// `not_found` when no note has the path.
    fn template_source(&self, template: &VaultPath) -> Result<&str, ApiError> {
        self.notes
            .get(template)
            .map(crate::format::ParsedNote::source)
            .ok_or_else(|| {
                ApiError::not_found(format!("no template `{template}`")).with_field("template")
            })
    }

    /// What "Insert template" puts at the cursor of the note `into` (R-3.10.39): the template's
    /// body without frontmatter and title, ids dropped and variables filled in, `{{title}}` being
    /// `into`'s title, with the offset `{{cursor}}` gives.
    ///
    /// # Errors
    /// `not_found` (field `template`) when no note has the path.
    pub fn template_text(
        &self,
        template: &VaultPath,
        into: Option<&VaultPath>,
    ) -> Result<Expanded, ApiError> {
        let source = self.template_source(template)?;
        let title = into
            .and_then(|p| self.notes.get(p))
            .map_or("", |n| n.title.as_str());
        Ok(template_body(source, &self.template_vars(title, None)))
    }

    /// A new note's text from `template` (R-3.10.39): its expansion titled `name`.
    pub(super) fn note_from_template(
        &self,
        template: &VaultPath,
        name: &str,
    ) -> Result<String, ApiError> {
        let source = self.template_source(template)?;
        Ok(expand_template(source, &self.template_vars(name, None)).text)
    }

    /// A new daily note's text for `date` (R-3.3.98): the daily template's expansion, titled
    /// with the date and `{{date}}` being that day, when `daily_template` names a note; else
    /// the starter Daily note's (any locale's name, the first by path) when the templates folder
    /// has one (R-3.1.88); else `# YYYY-MM-DD` (notes-round §Q8 (a)). A `daily_template` naming
    /// no note is passed over, so the day's note always opens.
    pub(super) fn daily_note_text(&self, date: jiff::civil::Date) -> String {
        let day = date.to_string();
        let template = self.config().daily_template.clone();
        let configured = template.as_ref().and_then(|t| {
            self.notes.get(t).or_else(|| {
                self.notes
                    .values()
                    .find(|n| n.path.case_key() == t.case_key())
            })
        });
        let starter = || {
            self.notes.values().find(|n| {
                self.index.is_template(&n.path) && is_starter_daily_note(n.path.file_name())
            })
        };
        let source = configured
            .or_else(starter)
            .map(crate::format::ParsedNote::source);
        match source {
            Some(source) => expand_template(source, &self.template_vars(&day, Some(date))).text,
            None => format!("# {day}\n"),
        }
    }

    /// Adds `template`'s tasks at `target` as `actor` (R-3.10.39), in one change.
    ///
    /// # Errors
    /// `not_found` (field `template`); `invalid` when it has no tasks; as `create_task`'s target.
    pub(super) fn add_tasks_from_template(
        &mut self,
        template: &VaultPath,
        target: &Target,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let source = self.template_source(template)?.to_owned();
        let vars = self.template_vars("", None);
        self.run(
            &|set, _| {
                ops::add_task_lines(set, target, template, &|title| {
                    template_tasks(
                        &source,
                        &TemplateVars {
                            title: title.to_owned(),
                            ..vars.clone()
                        },
                    )
                })
            },
            actor,
            result,
        )?;
        Ok(())
    }

    /// Writes the starter templates of the set `locale` picks that the templates folder lacks
    /// (R-3.1.88, R-3.10.50) as `actor`, in one operation: a starter is there when a template note
    /// at any depth has its file name, letter case ignored. Each goes into the templates folder
    /// as an existing folder spells it; nothing is written when none is missing.
    ///
    /// # Errors
    /// `invalid` where the storage folds case and a parent folder is spelt otherwise
    /// (R-3.10.16); storage errors.
    pub(super) fn add_starter_templates(
        &mut self,
        locale: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let folder = self.templates_folder_as_spelt()?;
        self.check_folder_spelling(&folder)?;
        let dir = self.index.config().templates_dir.clone();
        let starters = starter_paths(starter_set(locale), &folder).map_err(|e| {
            ApiError::invalid(format!("a starter cannot be written in `{folder}`: {e}"))
        })?;
        self.run(
            &|notes, _| {
                let templates = notes
                    .notes()
                    .iter()
                    .filter(|n| is_template_in(&dir, &n.path))
                    .map(|n| &n.path);
                let changes = missing_starters(&starters, templates)
                    .into_iter()
                    .map(|(path, text)| FileChange::Create {
                        path,
                        content: text.to_owned(),
                    })
                    .collect();
                Ok(ops::OpOutcome {
                    changes,
                    ..ops::OpOutcome::default()
                })
            },
            actor,
            result,
        )?;
        Ok(())
    }

    /// The templates folder (R-3.1.75) as the vault spells it (R-3.10.50): as a note, a file or
    /// a shown empty folder spells it under another letter case (`Templates/` for `templates`);
    /// else as the config names it.
    ///
    /// # Errors
    /// Storage errors (listing the empty folders).
    fn templates_folder_as_spelt(&self) -> Result<VaultPath, ApiError> {
        let empties = self.vault.fs().shown_empty_folders()?;
        Ok(templates_folder_as_spelt(
            &self.config().templates(),
            self.notes.keys().chain(self.files.paths()),
            &empties,
        ))
    }

    /// Sets or removes `daily_template` in `config.toml` as `actor` (R-3.3.98).
    ///
    /// # Errors
    /// `not_found` (field `template`) for a note that does not exist; storage errors.
    pub(super) fn set_daily_template(
        &mut self,
        template: Option<&VaultPath>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        if let Some(t) = template {
            self.template_source(t)?;
        }
        let written =
            self.vault
                .edit_config_key("daily_template", template.map(VaultPath::as_str), actor);
        self.sync_index_config();
        if let Some(r) = written? {
            result.record(&r);
        }
        Ok(())
    }

    /// The bookmarks note as it is spelt, when it exists (letter case ignored).
    fn bookmarks_note(&self) -> VaultPath {
        let path = self.config().bookmarks();
        self.notes
            .keys()
            .find(|p| p.case_key() == path.case_key())
            .cloned()
            .unwrap_or(path)
    }

    /// The vault's bookmarks (R-3.3.99): each list item of the bookmarks note that holds a link,
    /// in order, with what its first link points at now (from the index alone); empty when the
    /// note does not exist.
    #[must_use]
    pub fn bookmarks(&self) -> Bookmarks {
        let path = self.bookmarks_note();
        let items = self.notes.get(&path).map_or_else(Vec::new, |note| {
            ops::bookmark_lines(note)
                .into_iter()
                .filter_map(|(line, i)| {
                    let l = note.links.get(i)?;
                    let link = LinkQuery {
                        kind: l.kind,
                        syntax: l.syntax,
                        target: l.target.clone(),
                        heading: l.heading.clone(),
                        from: None,
                    };
                    let state = self.link_state(&path, &link);
                    Some(Bookmark {
                        line,
                        link,
                        text: l.text.clone(),
                        state,
                    })
                })
                .collect()
        });
        Bookmarks {
            vault: self.id.clone(),
            path,
            items,
        }
    }

    /// Bookmarks `target` as `actor` (R-3.3.99): its link (`link_for`, so it resolves back)
    /// appended to the bookmarks note, made when missing; nothing when a bookmark already
    /// points there (the same note or file, and heading, letter case ignored).
    ///
    /// # Errors
    /// `invalid` (field `target`) for a task or a web address; as `link_for`.
    pub(super) fn bookmark(
        &mut self,
        target: &LinkTo,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let (at, heading) = match target {
            LinkTo::Note { path, heading } => (LinkTarget::Note(path.clone()), heading.as_deref()),
            LinkTo::File { path } => (LinkTarget::File(path.clone()), None),
            LinkTo::Task { .. } | LinkTo::Web { .. } => {
                return Err(ApiError::invalid(
                    "only notes, headings, views and files can be bookmarked",
                )
                .with_field("target"));
            }
        };
        let path = self.bookmarks_note();
        let link = self.link_for(&path, target, None, false)?;
        let already = self.bookmarks().items.iter().any(|b| {
            let r = LinkRef {
                kind: b.link.kind,
                syntax: b.link.syntax,
                target: b.link.target.clone(),
            };
            self.resolve_link(&path, &r).as_ref() == Some(&at)
                && b.link.heading.as_deref().map(fold) == heading.map(fold)
        });
        if already {
            return Ok(());
        }
        if let Some(folder) = path.parent() {
            self.check_folder_spelling(&folder)?;
        }
        self.run(
            &|set, _| ops::add_bookmark(set, &path, &link),
            actor,
            result,
        )?;
        Ok(())
    }

    /// Whether `l` is the link `written` (R-3.3.99): its kind, syntax, target and heading as
    /// `bookmarks()` gave them; a bookmark on the line with another link is not touched.
    fn is_written(l: &Link, written: &LinkQuery) -> bool {
        l.kind == written.kind
            && l.syntax == written.syntax
            && l.target == written.target
            && l.heading == written.heading
    }

    /// Removes or moves the bookmark on `line` (`to`) as `actor`, when its link is still
    /// `written` (R-3.3.99).
    ///
    /// # Errors
    /// `not_found` without a bookmarks note; `invalid` when `line` or `before` is no bookmark,
    /// or (field `link`) when `line` holds one with another link.
    pub(super) fn edit_bookmark(
        &mut self,
        line: u32,
        written: &LinkQuery,
        to: BookmarkEdit,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let path = self.bookmarks_note();
        let is_written = |l: &Link| Self::is_written(l, written);
        self.run(
            &|set, _| match to {
                BookmarkEdit::Remove => ops::remove_bookmark(set, &path, line, &is_written),
                BookmarkEdit::MoveBefore(before) => {
                    ops::move_bookmark(set, &path, line, &is_written, before)
                }
            },
            actor,
            result,
        )?;
        Ok(())
    }
}

/// What [`Session::edit_bookmark`] does with the bookmark (R-3.3.99).
#[derive(Debug, Clone, Copy)]
pub(super) enum BookmarkEdit {
    /// Remove its line.
    Remove,
    /// Move it before the bookmark on this line; `None`: after the last one.
    MoveBefore(Option<u32>),
}
