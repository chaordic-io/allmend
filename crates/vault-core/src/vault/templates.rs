// SPDX-License-Identifier: AGPL-3.0-or-later
//! The files `allmend init` creates besides the config (R-3.3.3): `AGENTS.md` (its text is in
//! [`super::guide`]), the inbox and the default views. The text follows
//! docs/spec/01-vault-format.md and docs/spec/02-queries.md.

/// `Inbox.md`, the default capture target (01 "Layout").
pub const INBOX_MD: &str = "# Inbox\n";

/// `views/Today.md`, the Today view (02 "Saved views are markdown files").
pub const TODAY_MD: &str = "# Today\n\n```query\n(due:<=today or start:today) is:open\nsort: p, due\ngroup: project\n```\n";

/// `views/Upcoming.md`: every open task with a due date, overdue ones first, by day
/// (docs/decisions/2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.md).
pub const UPCOMING_MD: &str =
    "# Upcoming\n\n```query\nhas:due is:open\nsort: due, p\ngroup: due\n```\n";

/// `views/By project.md`: every open task, dated or not, by project (the same decision).
pub const BY_PROJECT_MD: &str =
    "# By project\n\n```query\nis:open\nsort: due, p\ngroup: project\n```\n";

/// The files `allmend init` creates besides the config and the inbox (whose path the config
/// sets), by path, in the order it writes them.
pub const INIT_FILES: [(&str, &str); 4] = [
    ("AGENTS.md", super::guide::AGENTS_MD),
    ("views/Today.md", TODAY_MD),
    ("views/Upcoming.md", UPCOMING_MD),
    ("views/By project.md", BY_PROJECT_MD),
];

/// `.allmend/.gitignore` (R-3.3.117): git leaves out this computer's state (the write lock,
/// history, the search index). `/local/`, anchored, names exactly `.allmend/local/`
/// (docs/spikes/2026-12-03-bring-your-own-sync.md §2).
pub const GITIGNORE: &str = "# Allmend: this computer's own state (write lock, history, search index).\n# Never commit or sync it: each computer keeps its own.\n/local/\n";
