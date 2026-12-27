// SPDX-License-Identifier: AGPL-3.0-or-later
//! The full agent guide (R-3.3.73): what `allmend help agents` prints and the MCP resource
//! [`GUIDE_URI`] returns. It starts with the managed block of `AGENTS.md`
//! ([`vault_core::vault::GUIDE_BODY`]), so the two never drift, then adds the reference, the
//! command line, the MCP tools (from [`TOOLS`], so the list is the server's own) and the dos and
//! don'ts.

use std::fmt::Write as _;

use vault_core::vault::{GUIDE_BODY, GUIDE_REFERENCE, GUIDE_RULES};

use crate::server::{PROMPTS, WORK_ON_TASK};
use crate::service::TOOLS;

/// The MCP resource that holds the full guide (R-3.3.74).
pub const GUIDE_URI: &str = "allmend://guide";

/// The full guide's command-line section (R-3.3.73). A test in `vault-cli` pins it to the
/// commands `allmend` has: every command is here, and nothing else is.
pub const GUIDE_CLI: &str = r#"## Command line

Run `allmend <command> --help` for a command's options. Every command works on the vault at
`--vault <path>`, else the nearest folder at or above the current one with a `.allmend/`
folder; read commands print JSON with `--json`. Writes are recorded as the actor `cli`; `run`,
claims, `add`, `done`, `edit`, `undo`, `people add`/`rename`/`remove` and every `note` and `file` command but `note new` take `--as agent:<name>` (and
`--instance <name>` for one of several copies) to record them as that agent, and so do `folder
move` and `folder delete`. A `<note>` is a note's path, file name or title, as
a `[[link]]` names it.

| Command | What it does |
|---------|--------------|
| `allmend init [path] [--git [--dry-run]]` | create a vault: its config, `AGENTS.md`, the inbox and default views; `--git` also has git merge its notes with `allmend merge-driver` (on a vault that exists, only that) |
| `allmend merge-driver <base> <ours> <theirs> <path>` | git's merge driver for notes, set up by `init --git`: writes the merge into `<ours>`, clashes kept in a conflict callout |
| `allmend add <words…>` | add a task from natural language: `allmend add "Call Bob tomorrow 3pm #work p1"`; `>Name` sends it to a note or project, `#Name` files it in a project (made when there is none), and a typed `@project(key)` must name a project that exists (else refused, exit 1, nothing written) |
| `allmend ls [query]` | list tasks matching a query (default `is:open`) |
| `allmend show <id>` | show one task, with what is attached to it: one `attached:` line per file, then per note |
| `allmend done <id> [--force]` | complete a task; a recurring one gets its next instance; as an agent, only a task you have claimed (exit 7 with who holds it, `claim it first`) and only once it is ready (from its start date, else its due date; exit 7 before then); `--force` overrides both, for the person running you |
| `allmend comment <id> <text> [--edit <n>] [--delete <n>] [--as agent:<name>]` | comment on a task: a bullet of its `Comments:` list with the time and you as author; `--edit <n>` and `--delete <n>` change or remove your own comment number n, as `allmend show` numbers them |
| `allmend edit <id>` | change a task: `--title`, `--due`, `--start`, `--p high\|medium\|low`, `--status <name>`, `--project <key, title or folder name>` (the project must exist: make it with `allmend project new` first, else refused, exit 1, nothing written; so must one set with `--set project=`), `--set key=value`, `--unset key`, `--blocked-by <id>`, `--unblock <id>`, `--context <link>`, `--uncontext <link>`, `--context-text <text>` (each repeatable; `--context` attaches a note or task to the task's `Context:` list, `--context-text` adds a summary or note to it as text, `--uncontext` takes off a link or a text by its exact text); `--as agent:<name>` (and `--instance <name>`) records the change as that agent |
| `allmend context <id> [--exclude <name>] [--include <tier>]` | what to start a task with: the task and the text written for you in its `Context:` list, and links (never their content) to the notes and tasks attached to it and to what may matter (its blockers with their answers, its links, its project, its neighbours, related notes, recent changes, your rules for agents), each with why; open the ones you need (`allmend note show`, `allmend show`), it is a start, not a limit; `--exclude` leaves out a found item by its name (a path, `path#heading`, a task id, or `path:line` for a task without one); `--include attached` gives the task and its list alone; `--json` gives MCP `get_task_context`'s shape |
| `allmend claim <id> [--as <who>] [--instance <name>] [--force]` | claim a task: set the vault's claim status and assign it, only if nobody else holds it (exit 7 with who holds it) and, for an agent, once it is ready (from its start date, else its due date; exit 7 saying when, `--force` overrides); with a sync server, only once the server has committed it (offline: exit 6) |
| `allmend release <id> [--as <who>] [--instance <name>]` | release a claim: remove the claim status and the assignee the claim added; an agent releases only its own |
| `allmend next --for <who> [--claim] [--instance <name>]` | the next task for an assignee (the first claimable open one by priority, then due date; for an agent only a ready one, from its start date, else its due date); `--claim` claims it |
| `allmend search <words…> [--kind notes\|tasks\|files\|all] [--limit N]` | ranked full-text search over notes, tasks and the text of PDFs, best first, with snippets; a PDF hit gives its page (`file <path> p.<page>`); `"phrases"`, and query terms (`#tag`, `due:`, `is:`) filter |
| `allmend index status` | the device's search index: notes, tasks, PDFs read, size, language, last update |
| `allmend index rebuild [--pdfs]` | rebuild the search index from the notes and the PDF text already read; `--pdfs` reads every PDF again |
| `allmend index update [--retry]` | read the vault's PDFs now, to the end; `--retry` tries those too large to open again |
| `allmend daily [--date YYYY-MM-DD]` | print the path of today's daily note (`daily_note` in the config), creating the note when it is missing |
| `allmend lint [--fix]` | check the vault; `--fix` writes the canonical forms; it lists sync tools' conflict copies (`sync-conflict-copy`) and git's markers (`git-conflict-markers`), which a person resolves in the app, and notes that may be copies (`possible-sync-conflict-copy`), which may be ordinary notes: leave them all; `git-tracks-local-state` (on `.allmend/local`) means the git repository the vault is in tracks this computer's own state: tell the person its one-time fix, `git rm -r --cached .allmend/local` in the vault's folder, then a commit; don't run it yourself |
| `allmend attach <file> (--note <note> [--heading <h>] \| --task <id>)` | copy a file into the attachments folder and link it from the note, or, with `--task`, attach it to the task: its link goes into the task's `Context:` list, as the app's "Attach file" and MCP's `add_attachment` with `task` write it; attach a note to a task with `allmend edit <id> --context [[Note]]` |
| `allmend attachments [--note <note>]` | the files that are not notes, with the notes linking to them |
| `allmend note new <title> [--template <name>]` | create a note, from a template with `--template` |
| `allmend templates` | the templates: the notes in the templates folder, by title |
| `allmend procedures [--project <project>]` | the procedures: the notes marked `type: procedure`, with their project and inputs; a project's own first with `--project` |
| `allmend stats [notes\|tasks\|actors\|agents\|orphans\|broken\|hubs\|untouched] [--days <n>] [--project <key>] [--actor <actor>] [--tag <tag>] [--all-work] [--limit <n>] [--cursor <next>] [--months <n>]` | numbers from the index and history (MCP `vault_stats`): link counts, tasks by status and done per day, what each actor did per UTC day, each agent's track record (`agents`: yours too, with counts and ranges, no score), or a page of a note-health list; no kind gives the notes and tasks summaries |
| `allmend graph [--centre <path or id>] [--depth <n>] [--max-nodes <n>] [--tasks] [--folder <folder>] [--tag <tag>]` | the link graph, bounded (MCP `get_graph`): a note's neighbourhood, or an overview clustered by sub-folder above `--max-nodes`; text lists nodes, then edges as `a -> b (n)` |
| `allmend people` | whom tasks can be assigned to: the vault's people (collaborators, or a synced vault's members), its agents and the handles in use, each with its handle and open tasks; assign with the handle exactly |
| `allmend people [add <name> [--handle <handle>] \| rename <handle> <name> \| remove <handle>] [--as agent:<name>] [--instance <name>]` | a local vault's collaborators (names to assign tasks to; no access): add one (the handle comes from the name unless given), change a display name (the handle and every task stay), or remove one (tasks keep the assignment) |
| `allmend run <procedure> [--set name=value]… [--note <note>] [--heading <heading>] [--project <project>] [--title <title>] [--as agent:<name>] [--instance <name>]` | start a procedure: one task for the run with its steps as subtasks, `{{inputs}}` filled in; decide a decision with `allmend done <id> --option <n>`, which adds the chosen branch |
| `allmend procedure mark <note>` | make a note a procedure: `type: procedure` in its frontmatter |
| `allmend procedure unmark <note>` | make a procedure a plain note again; the note stays |
| `allmend note show <note> [--at <change>]` | print a note's text; `--json` gives its `path`, `rev` and `content`; `--at` prints a version from `note history` |
| `allmend note write <note> [--if-rev <rev>] [--file <path>]` | replace a note's whole text with stdin (or the file); a note that exists needs `--if-rev` with the rev `note show --json` gave, and is refused when it changed since; without it, only a new note (a path ending in `.md`) is written |
| `allmend note append <note> [text] [--heading <heading>]` | append the text (or stdin) to a note, under the heading if given; a missing note is created when `<note>` is a path ending in `.md` |
| `allmend note edit <note> --replace <old> --with <new> [--if-rev <rev>]` | replace text that occurs exactly once in the note, as written; repeatable, the edits may not overlap |
| `allmend note rename <note> <name>` | rename a note in its folder; links to it are rewritten, its heading stays |
| `allmend note move <note> <folder>` | move a note into a folder; links to it are rewritten |
| `allmend note delete <note> [--redirect <note>]` | delete a note; `allmend undo <change>` brings it back; `--redirect` first points every link to it at another note, so merging two notes breaks no link (nothing changes if a link can't be pointed there) |
| `allmend note history <note> [--limit N]` | a note's versions, newest first, as far as history keeps them: who, when, what, and the change id each version has |
| `allmend note restore <note> --to <change> [--if-rev <rev>]` | write a version back as a new change (`allmend undo` takes it back); a deleted note comes back; you restore only over your own changes |
| `allmend note deleted [--since <time>]` | the notes deleted within the history's retention, with the change `note restore --to` takes |
| `allmend file add <file> [--folder <folder>]` | copy a file that is not a note into a folder of the vault; a taken name is refused |
| `allmend file rename <path> <name>` | rename a file that is not a note; links to it are rewritten |
| `allmend file move <path> <folder>` | move a file that is not a note into a folder; links to it are rewritten |
| `allmend file delete <path>` | delete a file that is not a note; `allmend undo <change>` brings it back |
| `allmend folder new <path>` | create an empty folder |
| `allmend folder move <folder> <path>` | move or rename a folder with everything in it; links to what it holds are rewritten, missing folders are made, a taken path is refused |
| `allmend folder delete <folder> [--recursive]` | delete a folder through history (`allmend undo` brings each file back); one that holds anything needs `--recursive` |
| `allmend project new <name> [--in <folder>]` | create a project folder with its `index.md` (default: at the vault's root) |
| `allmend project mark <folder>` | make a folder a project: `type: project` in its `index.md`, created when missing |
| `allmend project unmark <folder>` | make a project folder a plain folder again; its `index.md` stays |
| `allmend project status <project> <status> [--complete-open]` | set a project's `status:` (`active`, `paused`, `done`, `archived`); done and archived projects' open tasks leave the task lists |
| `allmend history` | the change history: who changed which file, when |
| `allmend undo <change>` | undo one change from the history |
| `allmend undo --since <time> [--actor <who>] [--until <time>] [--dry-run]` | undo your changes (with `--as`) or an actor's since a time, newest first: what can be undone cleanly is, the rest is listed and left (exit 4); `--dry-run` lists without writing; you undo only your own changes |
| `allmend mcp [--as agent:<name>] [--instance <name>] [--read-only]` | serve the vault to an agent over MCP on stdin and stdout; `--as` names the agent its writes are attributed to (default: the client's own name), `--read-only` offers only the read tools |
| `allmend login <server>` | log in to a sync server |
| `allmend clone <server>/<vault-id>` | make a local folder that syncs with a vault on a server |
| `allmend remote add <server>/<vault-id>` | attach this vault to a vault on a server |
| `allmend sync` | sync once: pull, then push |
| `allmend watch [--as <actor>]` | watch the folder for outside edits and keep syncing |
| `allmend token create --name <name>` | create an agent token on the vault's server |
| `allmend check --code <code>` | in a sandbox, answer the app's "Check connection" with the code it shows: same vault, your changes reaching the app, the write lock shared, the files the person's |
| `allmend help agents` | print this guide |
"#;

/// The full guide (R-3.3.73).
#[must_use]
pub fn full_guide() -> String {
    let mut out = String::new();
    for part in [GUIDE_BODY, GUIDE_REFERENCE, GUIDE_CLI] {
        out.push_str(part);
        out.push('\n');
    }
    out.push_str(
        "## MCP tools\n\n`allmend mcp` (stdio) and a sync server's `/mcp` offer these tools; a \
         read-only connection offers only the read tools.\n\n| Tool | Reads only | What it does |\n\
         |------|------------|--------------|\n",
    );
    for t in &TOOLS {
        let reads = if t.read_only { "yes" } else { "no" };
        let what = t.description.replace('|', "\\|");
        let _ = writeln!(out, "| `{}` | {reads} | {what} |", t.name);
    }
    out.push_str(
        "\nResources: every note as `vault://<vault>/<path>`, and this guide as \
         `allmend://guide`. Prompts: ",
    );
    let prompts: Vec<String> = PROMPTS
        .iter()
        .map(|(n, _, _)| format!("`{n}`"))
        .chain(std::iter::once(format!("`{} {{id}}`", WORK_ON_TASK.0)))
        .collect();
    out.push_str(&prompts.join(", "));
    out.push_str(".\n\n");
    out.push_str(GUIDE_RULES);
    out
}

#[cfg(test)]
mod tests {
    use vault_core::vault::{AGENTS_MD, GUIDE_ESSENTIALS};

    use super::*;

    #[test]
    fn r_3_3_73_the_full_guide_starts_with_the_managed_block_s_text() {
        // One source: the AGENTS.md block's text, word for word, then the reference.
        let guide = full_guide();
        assert!(guide.starts_with(GUIDE_BODY));
        assert!(AGENTS_MD.contains(GUIDE_BODY));
        for part in [GUIDE_REFERENCE, GUIDE_CLI, GUIDE_RULES] {
            assert!(guide.contains(part));
        }
        for needle in [
            "## Task tokens",
            "@remind(datetime)",
            "## Queries",
            "due:overdue",
            "## Command line",
            "## MCP tools",
            "## Dos and don'ts",
            GUIDE_URI,
        ] {
            assert!(guide.contains(needle), "{needle}");
        }
    }

    #[test]
    fn r_3_3_73_every_mcp_tool_and_prompt_is_in_the_guide() {
        let guide = full_guide();
        for t in &TOOLS {
            let reads = if t.read_only { "yes" } else { "no" };
            let what = t.description.replace('|', "\\|");
            let row = format!("| `{}` | {reads} | {what} |", t.name);
            assert!(guide.contains(&row), "{}", t.name);
        }
        for (name, _, _) in &PROMPTS {
            assert!(guide.contains(&format!("`{name}`")), "{name}");
        }
    }

    // R-3.3.122: an agent on the command line reads the same rule for `git-tracks-local-state`
    // as one on MCP: tell the person the one-time fix, don't run it.
    #[test]
    fn r_3_3_122_the_cli_lint_row_says_not_to_run_the_git_fix() {
        let rule = "`git-tracks-local-state` (on `.allmend/local`) means the git repository the vault is in tracks this computer's own state: tell the person its one-time fix, `git rm -r --cached .allmend/local` in the vault's folder, then a commit; don't run it yourself";
        let lint = TOOLS
            .iter()
            .find(|t| t.name == "lint")
            .unwrap_or_else(|| panic!("the lint tool"));
        assert!(lint.description.contains(rule));
        let row = GUIDE_CLI
            .lines()
            .find(|l| l.starts_with("| `allmend lint"))
            .unwrap_or_else(|| panic!("the lint row"));
        assert!(row.contains(rule), "{row}");
    }

    #[test]
    fn r_3_3_74_the_essentials_point_at_the_guide_resource() {
        assert!(GUIDE_ESSENTIALS.contains(GUIDE_URI));
        assert!(GUIDE_ESSENTIALS.contains("@id"));
        assert!(GUIDE_ESSENTIALS.contains("expected_rev"));
    }
}
