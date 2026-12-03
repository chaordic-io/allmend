// SPDX-License-Identifier: AGPL-3.0-or-later
//! Saved views made from the app's search (R-3.10.23, R-3.6.55 "Save as view"): a note under the
//! views folder holding `# <name>` and a `query` block, one change through history as the given
//! actor, so it can be undone.

use super::api::ApplyResult;
use super::files::{created_path, note_stem};
use super::{ApiError, Session};
use crate::history::Actor;
use crate::ops::{self, FileChange};
use crate::paths::VaultPath;

/// The text of a view named `name` holding `query`, laid out as the views `allmend init`
/// writes (`crate::vault::templates::TODAY_MD`): the heading, a blank line, the `query` block
/// and a final newline. The query's trailing blank lines are dropped; its line endings become
/// `\n`. The fence is longer than any run of backticks in the query, so no line of it can close
/// the block (`CommonMark`, R-3.1.8).
pub(crate) fn view_text(name: &str, query: &str) -> String {
    let query = query.replace("\r\n", "\n").replace('\r', "\n");
    let query = query.trim_end_matches(['\n', ' ', '\t']);
    let longest = query.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    if query.is_empty() {
        format!("# {name}\n\n{fence}query\n{fence}\n")
    } else {
        format!("# {name}\n\n{fence}query\n{query}\n{fence}\n")
    }
}

impl Session {
    /// Makes the view `name` holding `query` as `actor` (R-3.10.23): `<views folder>/<stem>.md`,
    /// the stem made portable as `create_note` makes it (R-3.10.15); `created` is its path.
    ///
    /// # Errors
    /// `invalid` for a query the query language refuses (with the parser's message; nothing is
    /// written), a name that is empty or more than one line, or a views folder that is not a
    /// portable folder; `conflict` when a view of that file name exists (letter case ignored);
    /// storage errors.
    pub(crate) fn create_view(
        &mut self,
        name: &str,
        query: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        crate::query::parse(query).map_err(|e| {
            ApiError::invalid(format!("the query does not parse: {e} ({})", e.key()))
                .with_field("query")
        })?;
        let name = super::files::one_line(name, "view's name").map_err(|e| e.with_field("name"))?;
        let name = name.as_str();
        if name.is_empty() {
            return Err(ApiError::invalid("a view needs a name").with_field("name"));
        }
        let views = self.index.config().views_dir.trim_matches('/').to_owned();
        let folder = VaultPath::new(&views).map_err(|e| {
            ApiError::invalid(format!("the views folder `{views}` is not portable: {e}"))
        })?;
        let path = folder
            .join(&format!("{}.md", note_stem(name)))
            .map_err(|e| ApiError::invalid(format!("`{name}` cannot name a file: {e}")))?;
        self.check_folder_spelling(&folder)?;
        let content = view_text(name, query);
        let applied = self.run(
            &|set, _| {
                if set
                    .notes()
                    .iter()
                    .any(|n| n.path.case_key() == path.case_key())
                {
                    return Err(ops::OpError::Exists(path.clone()));
                }
                Ok(ops::OpOutcome {
                    changes: vec![FileChange::Create {
                        path: path.clone(),
                        content: content.clone(),
                    }],
                    ..ops::OpOutcome::default()
                })
            },
            actor,
            result,
        )?;
        result.created = created_path(&applied);
        Ok(())
    }
}
