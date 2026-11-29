//! The full agent guide (R-3.3.73): what `mimirbase help agents` prints and the MCP resource
//! [`GUIDE_URI`] returns. It starts with the managed block of `AGENTS.md`
//! ([`vault_core::vault::GUIDE_BODY`]), so the two never drift, then adds the reference, the
//! command line, the MCP tools (from [`TOOLS`], so the list is the server's own) and the dos and
//! don'ts.

use std::fmt::Write as _;

use vault_core::vault::{GUIDE_BODY, GUIDE_REFERENCE, GUIDE_RULES};

use crate::server::PROMPTS;
use crate::service::TOOLS;

/// The MCP resource that holds the full guide (R-3.3.74).
pub const GUIDE_URI: &str = "mimirbase://guide";

/// The full guide's command-line section (R-3.3.73). A test in `vault-cli` pins it to the
/// commands `mimirbase` has: every command is here, and nothing else is.
pub const GUIDE_CLI: &str = r#"## Command line

Run `mimirbase <command> --help` for a command's options. Every command works on the vault at
`--vault <path>`, else the nearest folder at or above the current one with a `.mimirbase/`
folder; read commands print JSON with `--json`. Writes are recorded as the actor `cli` (claims
with `--as agent:<name>` as that agent).

| Command | What it does |
|---------|--------------|
| `mimirbase init [path]` | create a vault: its config, `AGENTS.md`, the inbox and default views |
| `mimirbase add <words…>` | add a task from natural language: `mimirbase add "Call Bob tomorrow 3pm #work p1"` |
| `mimirbase ls [query]` | list tasks matching a query (default `is:open`) |
| `mimirbase show <id>` | show one task |
| `mimirbase done <id>` | complete a task; a recurring one gets its next instance |
| `mimirbase edit <id>` | change a task: `--title`, `--due`, `--start`, `--p high\|medium\|low`, `--status <name>`, `--project`, `--set key=value`, `--unset key`, `--blocked-by <id>`, `--unblock <id>` (each repeatable) |
| `mimirbase claim <id> [--as <who>] [--instance <name>] [--force]` | claim a task: set the vault's claim status and assign it, only if nobody else holds it (exit 7 with who holds it); with a sync server, only once the server has committed it (offline: exit 6) |
| `mimirbase release <id> [--as <who>] [--instance <name>]` | release a claim: remove the claim status and the assignee the claim added; an agent releases only its own |
| `mimirbase next --for <who> [--claim] [--instance <name>]` | the next task for an assignee (the first claimable open one by priority, then due date); `--claim` claims it |
| `mimirbase search <words…> [--kind notes\|tasks\|all] [--limit N]` | ranked full-text search over notes and tasks, best first, with snippets; `"phrases"`, and query terms (`#tag`, `due:`, `is:`) filter |
| `mimirbase index status` | the device's search index: notes, tasks, size, language, last update |
| `mimirbase index rebuild` | rebuild the search index from the notes |
| `mimirbase lint [--fix]` | check the vault; `--fix` writes the canonical forms |
| `mimirbase attach <file> --note <note>` | copy a file into the attachments folder and link it from the note |
| `mimirbase attachments [--note <note>]` | the files that are not notes, with the notes linking to them |
| `mimirbase note new <title>` | create a note |
| `mimirbase folder new <path>` | create an empty folder |
| `mimirbase project new <name> [--in <folder>]` | create a project folder with its `index.md` (default: at the vault's root) |
| `mimirbase project mark <folder>` | make a folder a project: `type: project` in its `index.md`, created when missing |
| `mimirbase project unmark <folder>` | make a project folder a plain folder again; its `index.md` stays |
| `mimirbase project status <project> <status> [--complete-open]` | set a project's `status:` (`active`, `paused`, `done`, `archived`); done and archived projects' open tasks leave the task lists |
| `mimirbase history` | the change history: who changed which file, when |
| `mimirbase undo <change>` | undo one change from the history |
| `mimirbase mcp [--instance <name>]` | serve the vault to an agent over MCP on stdin and stdout |
| `mimirbase login <server>` | log in to a sync server |
| `mimirbase clone <server>/<vault-id>` | make a local folder that syncs with a vault on a server |
| `mimirbase remote add <server>/<vault-id>` | attach this vault to a vault on a server |
| `mimirbase sync` | sync once: pull, then push |
| `mimirbase watch [--as <actor>]` | watch the folder for outside edits and keep syncing |
| `mimirbase token create --name <name>` | create an agent token on the vault's server |
| `mimirbase help agents` | print this guide |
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
        "## MCP tools\n\n`mimirbase mcp` (stdio) and a sync server's `/mcp` offer these tools; a \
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
         `mimirbase://guide`. Prompts: ",
    );
    let prompts: Vec<String> = PROMPTS.iter().map(|(n, _, _)| format!("`{n}`")).collect();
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

    #[test]
    fn r_3_3_74_the_essentials_point_at_the_guide_resource() {
        assert!(GUIDE_ESSENTIALS.contains(GUIDE_URI));
        assert!(GUIDE_ESSENTIALS.contains("@id"));
        assert!(GUIDE_ESSENTIALS.contains("expected_rev"));
    }
}
