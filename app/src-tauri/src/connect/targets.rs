// SPDX-License-Identifier: AGPL-3.0-or-later
//! Connect's targets as data (R-3.6.75; docs/proposals/agents-in-the-app.md §2 and §3.2, as
//! step 0 verified them): one row per agent app. A new agent app is one row; the engine reads
//! the rows and has no branch per app (E4).

use super::format::Format;

/// An operating system, as Connect tells them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    /// Linux and the other Unixes but macOS.
    Linux,
    /// macOS.
    Macos,
    /// Windows.
    Windows,
}

impl Os {
    /// This computer's.
    #[must_use]
    pub fn current() -> Self {
        Self::from_name(std::env::consts::OS)
    }

    /// By the name [`std::env::consts::OS`] gives.
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name {
            "macos" => Self::Macos,
            "windows" => Self::Windows,
            _ => Self::Linux,
        }
    }
}

/// The folder a path starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    /// The home folder.
    Home,
    /// `$XDG_CONFIG_HOME`, else `~/.config` (also on macOS, where some CLIs use it).
    DotConfig,
    /// `~/Library/Application Support` (macOS).
    AppSupport,
    /// `%APPDATA%` (Windows).
    AppData,
    /// `%LOCALAPPDATA%` (Windows).
    LocalAppData,
    /// An absolute path (`/Applications/…`).
    Root,
}

/// A path on some OSes: `rel` (with `/`) under `base`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The OSes it applies to.
    pub os: &'static [Os],
    /// Where it starts.
    pub base: Base,
    /// The rest, `/`-separated.
    pub rel: &'static str,
}

const UNIX: &[Os] = &[Os::Linux, Os::Macos];
const ALL: &[Os] = &[Os::Linux, Os::Macos, Os::Windows];

/// One argument of a command Connect runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arg {
    /// Written as it is.
    Lit(&'static str),
    /// The server's name, `allmend-<vault>`.
    Server,
    /// The server's command and its arguments, each one argument.
    Line,
    /// The server as one JSON argument, `{"command": …, "args": […]}`.
    LineJson,
}

/// A row's own command (R-3.6.75): its program, how to add and remove our server, and whether
/// it runs in the vault folder (Claude Code's local scope binds to the folder it runs in).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandWay {
    /// The program, looked up on `PATH`.
    pub program: &'static str,
    /// Its arguments to add the server.
    pub add: &'static [Arg],
    /// Its arguments to remove it.
    pub remove: &'static [Arg],
    /// Whether it runs in the vault folder.
    pub in_vault: bool,
}

/// A field of the entry a row's file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The server's program.
    Command,
    /// The program's arguments.
    Args,
    /// The server's name.
    Server,
    /// A string.
    Str(&'static str),
    /// A boolean.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// A list of strings.
    StrList(&'static [&'static str]),
    /// An empty mapping.
    EmptyMap,
}

/// A row's config file (R-3.6.75): where it is per OS, the variable that moves it, its format,
/// the table our entry goes under, and the entry's fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileWay {
    /// The file, per OS; an OS without one is Copy setup there.
    pub places: &'static [Place],
    /// The variable naming the app's folder (`COPILOT_HOME`) and the file's name in it.
    pub moved_by: Option<(&'static str, &'static str)>,
    /// Its format.
    pub format: Format,
    /// The table our entry is a key of.
    pub table: &'static str,
    /// The entry's fields, in order.
    pub entry: &'static [(&'static str, Field)],
}

/// How a row connects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Its own command.
    Command(CommandWay),
    /// A file Connect edits.
    File(FileWay),
}

/// How the agent is set up inside the user's own sandbox (R-3.6.80): its own command, or its
/// config file's block, with the sandbox's paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxWay {
    /// The command to run in the sandbox.
    Command(&'static str, &'static [Arg]),
    /// The row's file block.
    File,
}

/// What the live check suggests when the agent doesn't call after a while (R-3.6.79).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Hint {
    /// Quit and reopen the app.
    Restart,
    /// Start a new session in the vault folder.
    NewSession,
    /// Reload its MCP servers (`/reload mcp`).
    Reload,
    /// Trust the folder.
    Trust,
}

/// One agent app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// Its id, stable (in `connections.json` and the UI).
    pub id: &'static str,
    /// Its product name, never translated.
    pub name: &'static str,
    /// The agent's default name (`agent:<name>`; §Q5 (a)).
    pub default_agent: &'static str,
    /// Programs whose presence on `PATH` detects it.
    pub programs: &'static [&'static str],
    /// Files or folders whose presence detects it.
    pub found_at: &'static [Place],
    /// How it connects.
    pub way: Way,
    /// How it is set up in the user's own sandbox, if it runs in one.
    pub sandbox: Option<SandboxWay>,
    /// The live check's hint.
    pub hint: Hint,
}

const JSON_ENTRY: &[(&str, Field)] = &[("command", Field::Command), ("args", Field::Args)];

/// Every row (R-3.6.75), in the order the UI lists them after the detected ones.
pub const TARGETS: &[Target] = &[
    Target {
        id: "claude-code",
        name: "Claude Code",
        default_agent: "claude",
        programs: &["claude"],
        found_at: &[Place {
            os: ALL,
            base: Base::Home,
            rel: ".claude.json",
        }],
        way: Way::Command(CommandWay {
            program: "claude",
            add: &[
                Arg::Lit("mcp"),
                Arg::Lit("add"),
                Arg::Lit("--scope"),
                Arg::Lit("local"),
                Arg::Server,
                Arg::Lit("--"),
                Arg::Line,
            ],
            remove: &[
                Arg::Lit("mcp"),
                Arg::Lit("remove"),
                Arg::Lit("--scope"),
                Arg::Lit("local"),
                Arg::Server,
            ],
            in_vault: true,
        }),
        sandbox: Some(SandboxWay::Command(
            "claude",
            &[
                Arg::Lit("mcp"),
                Arg::Lit("add"),
                Arg::Lit("--scope"),
                Arg::Lit("user"),
                Arg::Server,
                Arg::Lit("--"),
                Arg::Line,
            ],
        )),
        hint: Hint::NewSession,
    },
    Target {
        id: "copilot",
        name: "GitHub Copilot (CLI and VS Code)",
        default_agent: "copilot",
        programs: &["copilot", "code"],
        found_at: &[Place {
            os: ALL,
            base: Base::Home,
            rel: ".copilot",
        }],
        way: Way::File(FileWay {
            places: &[Place {
                os: ALL,
                base: Base::Home,
                rel: ".copilot/mcp-config.json",
            }],
            moved_by: Some(("COPILOT_HOME", "mcp-config.json")),
            format: Format::Json,
            table: "mcpServers",
            entry: &[
                ("type", Field::Str("local")),
                ("command", Field::Command),
                ("args", Field::Args),
                ("tools", Field::StrList(&["*"])),
            ],
        }),
        sandbox: Some(SandboxWay::Command(
            "copilot",
            &[
                Arg::Lit("mcp"),
                Arg::Lit("add"),
                Arg::Server,
                Arg::Lit("--"),
                Arg::Line,
            ],
        )),
        hint: Hint::Trust,
    },
    Target {
        id: "codex",
        name: "Codex CLI",
        default_agent: "codex",
        programs: &["codex"],
        found_at: &[Place {
            os: ALL,
            base: Base::Home,
            rel: ".codex",
        }],
        way: Way::File(FileWay {
            // Its Windows path isn't confirmed (§2 "(verify)"): Copy setup there.
            places: &[Place {
                os: UNIX,
                base: Base::Home,
                rel: ".codex/config.toml",
            }],
            moved_by: Some(("CODEX_HOME", "config.toml")),
            format: Format::Toml,
            table: "mcp_servers",
            entry: JSON_ENTRY,
        }),
        sandbox: Some(SandboxWay::Command(
            "codex",
            &[
                Arg::Lit("mcp"),
                Arg::Lit("add"),
                Arg::Server,
                Arg::Lit("--"),
                Arg::Line,
            ],
        )),
        hint: Hint::NewSession,
    },
    Target {
        id: "gemini",
        name: "Gemini CLI",
        default_agent: "gemini",
        programs: &["gemini"],
        found_at: &[Place {
            os: ALL,
            base: Base::Home,
            rel: ".gemini",
        }],
        way: Way::Command(CommandWay {
            program: "gemini",
            // `-s user`: its default scope is the project, a file in the vault folder.
            add: &[
                Arg::Lit("mcp"),
                Arg::Lit("add"),
                Arg::Lit("-s"),
                Arg::Lit("user"),
                Arg::Server,
                Arg::Line,
            ],
            remove: &[
                Arg::Lit("mcp"),
                Arg::Lit("remove"),
                Arg::Lit("-s"),
                Arg::Lit("user"),
                Arg::Server,
            ],
            in_vault: false,
        }),
        sandbox: Some(SandboxWay::Command(
            "gemini",
            &[
                Arg::Lit("mcp"),
                Arg::Lit("add"),
                Arg::Lit("-s"),
                Arg::Lit("user"),
                Arg::Server,
                Arg::Line,
            ],
        )),
        hint: Hint::NewSession,
    },
    Target {
        id: "claude-desktop",
        name: "Claude Desktop",
        default_agent: "claude-desktop",
        programs: &[],
        found_at: &[
            Place {
                os: &[Os::Macos],
                base: Base::Root,
                rel: "Applications/Claude.app",
            },
            Place {
                os: &[Os::Macos],
                base: Base::AppSupport,
                rel: "Claude",
            },
            Place {
                os: &[Os::Windows],
                base: Base::AppData,
                rel: "Claude",
            },
            Place {
                os: &[Os::Linux],
                base: Base::DotConfig,
                rel: "Claude",
            },
        ],
        way: Way::File(FileWay {
            places: &[
                Place {
                    os: &[Os::Macos],
                    base: Base::AppSupport,
                    rel: "Claude/claude_desktop_config.json",
                },
                Place {
                    os: &[Os::Windows],
                    base: Base::AppData,
                    rel: "Claude/claude_desktop_config.json",
                },
                Place {
                    os: &[Os::Linux],
                    base: Base::DotConfig,
                    rel: "Claude/claude_desktop_config.json",
                },
            ],
            moved_by: None,
            format: Format::Json,
            table: "mcpServers",
            entry: JSON_ENTRY,
        }),
        sandbox: None,
        hint: Hint::Restart,
    },
    Target {
        id: "cursor",
        name: "Cursor",
        default_agent: "cursor",
        programs: &["cursor"],
        found_at: &[
            Place {
                os: ALL,
                base: Base::Home,
                rel: ".cursor",
            },
            Place {
                os: &[Os::Macos],
                base: Base::Root,
                rel: "Applications/Cursor.app",
            },
        ],
        way: Way::File(FileWay {
            places: &[Place {
                os: ALL,
                base: Base::Home,
                rel: ".cursor/mcp.json",
            }],
            moved_by: None,
            format: Format::Json,
            table: "mcpServers",
            entry: &[
                ("type", Field::Str("stdio")),
                ("command", Field::Command),
                ("args", Field::Args),
            ],
        }),
        sandbox: None,
        hint: Hint::Restart,
    },
    Target {
        id: "openclaw",
        name: "OpenClaw",
        default_agent: "openclaw",
        programs: &["openclaw"],
        found_at: &[Place {
            os: ALL,
            base: Base::Home,
            rel: ".openclaw",
        }],
        // Its file has a strict schema (an unknown key stops its Gateway): only its command.
        way: Way::Command(CommandWay {
            program: "openclaw",
            add: &[Arg::Lit("mcp"), Arg::Lit("set"), Arg::Server, Arg::LineJson],
            remove: &[Arg::Lit("mcp"), Arg::Lit("unset"), Arg::Server],
            in_vault: false,
        }),
        sandbox: None,
        hint: Hint::NewSession,
    },
    Target {
        id: "hermes",
        name: "Hermes Agent",
        default_agent: "hermes",
        programs: &["hermes"],
        found_at: &[
            Place {
                os: UNIX,
                base: Base::Home,
                rel: ".hermes",
            },
            Place {
                os: &[Os::Windows],
                base: Base::LocalAppData,
                rel: "hermes",
            },
        ],
        way: Way::File(FileWay {
            places: &[
                Place {
                    os: UNIX,
                    base: Base::Home,
                    rel: ".hermes/config.yaml",
                },
                Place {
                    os: &[Os::Windows],
                    base: Base::LocalAppData,
                    rel: "hermes/config.yaml",
                },
            ],
            moved_by: Some(("HERMES_HOME", "config.yaml")),
            format: Format::Yaml,
            table: "mcp_servers",
            entry: JSON_ENTRY,
        }),
        sandbox: Some(SandboxWay::File),
        hint: Hint::Reload,
    },
    Target {
        id: "goose",
        name: "Goose",
        default_agent: "goose",
        programs: &["goose"],
        found_at: &[
            Place {
                os: UNIX,
                base: Base::DotConfig,
                rel: "goose",
            },
            Place {
                os: &[Os::Windows],
                base: Base::AppData,
                rel: "Block/goose",
            },
        ],
        way: Way::File(FileWay {
            places: &[
                Place {
                    os: UNIX,
                    base: Base::DotConfig,
                    rel: "goose/config.yaml",
                },
                Place {
                    os: &[Os::Windows],
                    base: Base::AppData,
                    rel: "Block/goose/config/config.yaml",
                },
            ],
            moved_by: None,
            format: Format::Yaml,
            table: "extensions",
            entry: &[
                ("type", Field::Str("stdio")),
                ("name", Field::Server),
                ("enabled", Field::Bool(true)),
                ("cmd", Field::Command),
                ("args", Field::Args),
                ("env_keys", Field::StrList(&[])),
                ("envs", Field::EmptyMap),
                ("timeout", Field::Int(300)),
            ],
        }),
        sandbox: None,
        hint: Hint::Restart,
    },
];

/// The row with this id.
#[must_use]
pub fn target(id: &str) -> Option<&'static Target> {
    TARGETS.iter().find(|t| t.id == id)
}

/// Folders where agent CLIs are often installed though an app started from the desktop may
/// not have them on its `PATH` (R-3.6.75), under the home folder or absolute.
pub const EXTRA_DIRS: &[(Base, &str)] = &[
    (Base::Home, ".local/bin"),
    (Base::Root, "usr/local/bin"),
    (Base::Root, "opt/homebrew/bin"),
];
