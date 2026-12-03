// SPDX-License-Identifier: AGPL-3.0-or-later
//! Who made a change (docs/spec/03-agents-mcp-cli.md "Attribution"; R-3.3.8).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// The longest name an actor may carry, in bytes.
pub const MAX_NAME_BYTES: usize = 128;

/// Who made a change. Every write has one, and history records it (R-3.3.8).
///
/// Written as `user:<id>`, `device:<id>`, `agent:<name>`, `app`, `cli`, `system` or `external`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Actor {
    /// A person, by account id.
    User(String),
    /// A device, by device id (sync, a device's own watcher).
    Device(String),
    /// An agent, by its token or MCP client name.
    Agent(String),
    /// The app itself, for writes no person asked for directly.
    App,
    /// The command-line tool.
    Cli,
    /// The core's own maintenance (recurrence, id repair, init).
    System,
    /// A change made outside the vault's own write path, seen by the watcher.
    External,
}

/// What an agent's write records beside its actor (R-3.3.111; docs/proposals/agent-models.md):
/// the MCP client and its version (from `clientInfo`), and the model the agent stated. Every
/// part is optional; old records have none ("not stated").
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AgentDetails {
    /// The MCP client's `clientInfo.name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// The MCP client's `clientInfo.version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_version: Option<String>,
    /// The model, as the agent stated it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Why a stated model is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a model is 1 to 128 bytes of text, for example `claude-opus-4-5`")]
pub struct ModelError;

impl AgentDetails {
    /// Whether no part is known.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.client.is_none() && self.client_version.is_none() && self.model.is_none()
    }

    /// The details, `None` when no part is known.
    #[must_use]
    pub fn non_empty(self) -> Option<Self> {
        (!self.is_empty()).then_some(self)
    }

    /// `raw` as a part's text (R-3.3.111): control characters made spaces, trimmed, cut at
    /// [`MAX_NAME_BYTES`] on a character boundary (and trimmed again); `None` when empty.
    #[must_use]
    pub fn part(raw: &str) -> Option<String> {
        let spaced: String = raw
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let mut out = String::new();
        for c in spaced.trim().chars() {
            if out.len() + c.len_utf8() > MAX_NAME_BYTES {
                break;
            }
            out.push(c);
        }
        let out = out.trim_end();
        (!out.is_empty()).then(|| out.to_owned())
    }

    /// A stated model (R-3.3.112, R-3.3.113): [`AgentDetails::part`] of it.
    ///
    /// # Errors
    /// Nothing is left of it.
    pub fn model_text(raw: &str) -> Result<String, ModelError> {
        Self::part(raw).ok_or(ModelError)
    }
}

/// The broad kind of an actor, for the changes feed's filters (docs/spec/06-ux.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActorKind {
    /// `user:` actors.
    Person,
    /// `agent:` actors.
    Agent,
    /// `device:` actors.
    Device,
    /// `app`, `cli`, `system`.
    Tool,
    /// `external`.
    External,
}

/// Why a string is not an actor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not an actor: expected user:<id>, device:<id>, agent:<name>, app, cli, system or external, with a name of 1 to 128 bytes and no whitespace or control characters"
)]
pub struct ActorError(pub String);

impl Actor {
    /// The kind of actor.
    #[must_use]
    pub fn kind(&self) -> ActorKind {
        match self {
            Self::User(_) => ActorKind::Person,
            Self::Agent(_) => ActorKind::Agent,
            Self::Device(_) => ActorKind::Device,
            Self::App | Self::Cli | Self::System => ActorKind::Tool,
            Self::External => ActorKind::External,
        }
    }

    /// An agent actor, validating the name.
    ///
    /// # Errors
    /// The name is empty, too long, or contains whitespace or control characters.
    pub fn agent(name: &str) -> Result<Self, ActorError> {
        format!("agent:{name}").parse()
    }
}

impl Actor {
    /// The local actor for a change that came from the server: `user:`, `device:` and `agent:`
    /// map one to one (R-3.4.27). A wire id this type cannot hold (whitespace, control
    /// characters, over 128 bytes) is made into one it can ([`sanitised_name`]), so the history
    /// line it is written to reads back.
    #[must_use]
    pub fn from_wire(actor: &crate::sync::wire::Actor) -> Self {
        use crate::sync::wire::ActorKind as Wire;
        let id = sanitised_name(actor.id());
        match actor.kind() {
            Wire::User => Self::User(id),
            Wire::Device => Self::Device(id),
            Wire::Agent => Self::Agent(id),
        }
    }

    /// The actor this one is on the wire (R-3.4.27): `user:`, `device:` and `agent:` one to one;
    /// the local-only `app`, `cli`, `system` and `external` become the pushing device,
    /// `device:<device>`.
    ///
    /// # Errors
    /// The device id is empty or has a control character.
    pub fn to_wire(
        &self,
        device: &crate::sync::wire::DeviceId,
    ) -> Result<crate::sync::wire::Actor, crate::sync::wire::ParseError> {
        use crate::sync::wire::{Actor as WireActor, ActorKind as Wire};
        match self {
            Self::User(id) => WireActor::new(Wire::User, id),
            Self::Device(id) => WireActor::new(Wire::Device, id),
            Self::Agent(name) => WireActor::new(Wire::Agent, name),
            Self::App | Self::Cli | Self::System | Self::External => {
                WireActor::new(Wire::Device, device.as_str())
            }
        }
    }
}

/// `raw` as an actor name: whitespace and control characters replaced by `-`, cut at
/// [`MAX_NAME_BYTES`] on a character boundary, `unknown` when nothing is left. Always valid.
#[must_use]
pub fn sanitised_name(raw: &str) -> String {
    let mut name = String::new();
    for c in raw.chars() {
        let c = if c.is_whitespace() || c.is_control() {
            '-'
        } else {
            c
        };
        if name.len() + c.len_utf8() > MAX_NAME_BYTES {
            break;
        }
        name.push(c);
    }
    if name.is_empty() {
        "unknown".to_owned()
    } else {
        name
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && !name.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl FromStr for Actor {
    type Err = ActorError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ActorError(s.to_owned());
        let named = |name: &str, make: fn(String) -> Actor| {
            if valid_name(name) {
                Ok(make(name.to_owned()))
            } else {
                Err(err())
            }
        };
        match s.split_once(':') {
            Some(("user", name)) => named(name, Actor::User),
            Some(("device", name)) => named(name, Actor::Device),
            Some(("agent", name)) => named(name, Actor::Agent),
            Some(_) => Err(err()),
            None => match s {
                "app" => Ok(Self::App),
                "cli" => Ok(Self::Cli),
                "system" => Ok(Self::System),
                "external" => Ok(Self::External),
                _ => Err(err()),
            },
        }
    }
}

impl fmt::Display for Actor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::User(id) => write!(f, "user:{id}"),
            Self::Device(id) => write!(f, "device:{id}"),
            Self::Agent(name) => write!(f, "agent:{name}"),
            Self::App => f.write_str("app"),
            Self::Cli => f.write_str("cli"),
            Self::System => f.write_str("system"),
            Self::External => f.write_str("external"),
        }
    }
}

serde_as_text!(Actor);

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn r_3_3_8_actor_syntax() {
        // R-3.3.8
        let cases = [
            ("user:u-42", Actor::User("u-42".into()), ActorKind::Person),
            (
                "device:laptop",
                Actor::Device("laptop".into()),
                ActorKind::Device,
            ),
            (
                "agent:claude-laptop",
                Actor::Agent("claude-laptop".into()),
                ActorKind::Agent,
            ),
            ("app", Actor::App, ActorKind::Tool),
            ("cli", Actor::Cli, ActorKind::Tool),
            ("system", Actor::System, ActorKind::Tool),
            ("external", Actor::External, ActorKind::External),
        ];
        for (text, actor, kind) in cases {
            assert_eq!(text.parse::<Actor>().unwrap(), actor);
            assert_eq!(actor.to_string(), text);
            assert_eq!(actor.kind(), kind);
            let json = serde_json::to_string(&actor).unwrap();
            assert_eq!(json, format!("\"{text}\""));
            assert_eq!(serde_json::from_str::<Actor>(&json).unwrap(), actor);
        }
        let long = format!("agent:{}", "a".repeat(129));
        for bad in [
            "",
            "agent:",
            "agent:a b",
            "user:\u{7}",
            "bot:x",
            "App",
            "external:x",
            &long,
        ] {
            let err = bad.parse::<Actor>().unwrap_err();
            assert!(err.to_string().contains("not an actor"), "{bad}");
        }
        assert!(serde_json::from_str::<Actor>("\"nobody\"").is_err());
        assert_eq!(Actor::agent("mcp").unwrap(), Actor::Agent("mcp".into()));
        assert!(Actor::agent("").is_err());
        assert_eq!(
            serde_json::to_string(&ActorKind::Person).unwrap(),
            "\"person\""
        );
    }

    #[test]
    fn r_3_4_27_wire_actor_mapping() {
        // R-3.4.27
        let device: crate::sync::wire::DeviceId = "laptop-1".parse().unwrap();
        for (local, wire) in [
            (Actor::User("u1".into()), "user:u1"),
            (Actor::Device("d1".into()), "device:d1"),
            (Actor::Agent("claude".into()), "agent:claude"),
            (Actor::App, "device:laptop-1"),
            (Actor::Cli, "device:laptop-1"),
            (Actor::System, "device:laptop-1"),
            (Actor::External, "device:laptop-1"),
        ] {
            let on_wire = local.to_wire(&device).unwrap();
            assert_eq!(on_wire.to_string(), wire);
            if !matches!(local.kind(), ActorKind::Tool | ActorKind::External) {
                assert_eq!(Actor::from_wire(&on_wire), local);
            }
        }
        assert_eq!(
            Actor::from_wire(&"device:laptop-1".parse().unwrap()),
            Actor::Device("laptop-1".into())
        );
        assert!(Actor::User(String::new()).to_wire(&device).is_err());
    }

    proptest! {
        #[test]
        fn r_3_3_8_actor_round_trips(name in "[a-zA-Z0-9._@:-]{1,40}", which in 0..3u8) {
            // R-3.3.8
            let actor = match which {
                0 => Actor::User(name),
                1 => Actor::Device(name),
                _ => Actor::Agent(name),
            };
            prop_assert_eq!(actor.to_string().parse::<Actor>().unwrap(), actor);
        }
    }

    proptest! {
        // R-3.4.27: any id the wire accepts becomes an actor whose history text reads back.
        #[test]
        fn from_wire_round_trips_through_history_text(id in "[^\\p{Cc}]{1,200}", kind in 0u8..3) {
            use crate::sync::wire::{Actor as WireActor, ActorKind as Wire};
            let kind = [Wire::User, Wire::Device, Wire::Agent][usize::from(kind)];
            let Ok(wire) = WireActor::new(kind, &id) else { return Ok(()); };
            let actor = Actor::from_wire(&wire);
            prop_assert_eq!(actor.to_string().parse::<Actor>().unwrap(), actor);
        }
    }

    #[test]
    fn r_3_3_111_details_parts_are_trimmed_spaced_and_cut() {
        assert_eq!(
            AgentDetails::part("  claude-opus-4-5 \n").as_deref(),
            Some("claude-opus-4-5")
        );
        assert_eq!(
            AgentDetails::part("GPT\t5 mini").as_deref(),
            Some("GPT 5 mini")
        );
        assert_eq!(AgentDetails::part(" \u{7} "), None);
        assert_eq!(AgentDetails::part(""), None);
        let cut = AgentDetails::part(&"é".repeat(100)).unwrap();
        assert_eq!(cut, "é".repeat(64));
        assert!(AgentDetails::model_text("  ").is_err());
        assert_eq!(AgentDetails::model_text(" m ").unwrap(), "m");
        assert!(AgentDetails::default().is_empty());
        assert_eq!(AgentDetails::default().non_empty(), None);
        let json = serde_json::to_string(&AgentDetails {
            model: Some("m".into()),
            ..AgentDetails::default()
        })
        .unwrap();
        assert_eq!(json, r#"{"model":"m"}"#);
    }

    proptest! {
        // R-3.3.111: a part is never empty, never longer than 128 bytes, has no control
        // characters, no whitespace at either end, and is its own part.
        #[test]
        fn details_part_is_clean_and_stable(raw in "\\PC{0,200}|[\\s\\x00-\\x1f a-z]{0,20}") {
            if let Some(p) = AgentDetails::part(&raw) {
                prop_assert!(!p.is_empty() && p.len() <= MAX_NAME_BYTES);
                prop_assert!(!p.chars().any(char::is_control));
                prop_assert_eq!(p.trim(), p.as_str());
                prop_assert_eq!(AgentDetails::part(&p), Some(p.clone()));
            }
        }
    }

    #[test]
    fn a_wire_id_with_spaces_or_too_long_is_sanitised() {
        use crate::sync::wire::{Actor as WireActor, ActorKind as Wire};
        let wire = WireActor::new(Wire::Agent, "my bot").unwrap();
        assert_eq!(Actor::from_wire(&wire), Actor::Agent("my-bot".into()));
        let long = "é".repeat(100);
        let wire = WireActor::new(Wire::User, &long).unwrap();
        assert_eq!(Actor::from_wire(&wire), Actor::User("é".repeat(64)));
    }
}
