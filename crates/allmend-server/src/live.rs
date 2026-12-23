// SPDX-License-Identifier: AGPL-3.0-or-later
//! Live co-editing's server side (docs/SPEC.md R-3.9.15 to R-3.9.18; docs/proposals/app-sync.md
//! §3.15): who has which note open (presence), and the relay of a live session's messages between
//! the participants of one note.
//!
//! Everything here is in memory, per vault and per process, and never stored: not in the vault,
//! not in history, not in the account database. Replicas share it through Postgres `NOTIFY` on
//! [`crate::db::LIVE_CHANNEL`], as they share revisions; a message longer than one notification
//! takes is cut into parts ([`notify_payloads`]) and put together again on the other side
//! ([`Parts`]).
//!
//! A *participant* is one open editor of one app (a random id the app makes), owned by the person
//! whose device or web session first announced it. Its presence lasts while it sends a heartbeat
//! at least every [`EXPIRES`] and its event stream is open, so a closed tab or a lost connection
//! ends it within a heartbeat or two.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// How often an app repeats its presence (docs/proposals/app-sync.md §3.15, a convention).
pub const HEARTBEAT: Duration = Duration::from_secs(15);
/// A presence not repeated for this long is gone: three missed heartbeats.
pub const EXPIRES: Duration = Duration::from_secs(45);
/// The most participants one vault has at once; more are refused (429-like `validation_failed`).
pub const MAX_PARTICIPANTS: usize = 256;
/// The largest relay request: a session's first state of a large note fits.
pub const RELAY_BODY_LIMIT: usize = 1024 * 1024;
/// The longest note path a presence names (bytes).
pub const MAX_NOTE_BYTES: usize = 1024;
/// The largest notification payload sent (Postgres takes up to 8000 bytes).
pub const NOTIFY_BYTES: usize = 7000;
/// How long the parts of a cut message wait for the rest.
const PARTS_WAIT: Duration = Duration::from_secs(30);
/// The most cut messages waiting for parts at once.
const PARTS_PENDING: usize = 64;

/// Whether `id` can name a participant: 16 to 64 of `A-Z a-z 0-9 _ -`.
#[must_use]
pub fn valid_participant(id: &str) -> bool {
    (16..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Whether `note` can name a note in a presence: a non-empty path of at most [`MAX_NOTE_BYTES`]
/// without control characters. Presence never reads the vault: a path that names no file only
/// matches nobody else's.
#[must_use]
pub fn valid_note(note: &str) -> bool {
    !note.is_empty() && note.len() <= MAX_NOTE_BYTES && !note.chars().any(char::is_control)
}

/// Whether `data` is a relay message the server passes on unread: standard base64, so the event
/// that carries it stays one line.
#[must_use]
pub fn valid_data(data: &str) -> bool {
    !data.is_empty()
        && data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
}

/// One participant's presence, as members see it on the event stream (R-3.9.15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    /// The participant (one open editor).
    pub participant: String,
    /// Who: `user:<id>`, named by the vault's member list.
    pub actor: String,
    /// The note open.
    pub note: String,
    /// When the note was opened (milliseconds since the Unix epoch, the server's clock): the
    /// first to open it writes a session's text (R-3.9.17).
    pub since: u64,
    /// Whether the participant may write: only editors join a session.
    pub editor: bool,
}

/// What a presence request asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announce {
    /// The participant.
    pub participant: String,
    /// The caller: `user:<id>`.
    pub actor: String,
    /// The note now open, or `None` when none is.
    pub note: Option<String>,
    /// Whether the caller may write in the vault.
    pub editor: bool,
}

/// Why a presence or a relay is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LiveError {
    /// The participant id is another person's.
    #[error("the participant is another person's")]
    NotYours,
    /// The vault has [`MAX_PARTICIPANTS`] already.
    #[error("too many participants in the vault")]
    Full,
    /// A relay for a note the participant does not have open.
    #[error("the participant does not have this note open")]
    NotOpen,
}

#[derive(Debug, Clone)]
struct Entry {
    presence: Presence,
    seen: Instant,
}

/// The presence of every vault this process knows of.
#[derive(Debug, Default)]
pub struct Rooms {
    vaults: HashMap<String, HashMap<String, Entry>>,
    /// The live event streams open here per (vault, participant, the person who opened them):
    /// only the participant's own streams keep its presence (R-3.9.17).
    streams: HashMap<(String, String, String), usize>,
}

impl Rooms {
    /// Sets a participant's presence from a request. `since_ms` is when the note counts as
    /// opened if it is newly open. Whether what members see changed.
    ///
    /// # Errors
    /// [`LiveError::NotYours`] when another person announced the participant;
    /// [`LiveError::Full`] for a new participant in a full vault.
    pub fn announce(
        &mut self,
        vault: &str,
        request: Announce,
        since_ms: u64,
        now: Instant,
    ) -> Result<Option<Presence>, LiveError> {
        let room = self.vaults.entry(vault.to_owned()).or_default();
        let existing = room.get(&request.participant);
        if existing.is_some_and(|e| e.presence.actor != request.actor) {
            return Err(LiveError::NotYours);
        }
        let Some(note) = request.note else {
            room.remove(&request.participant);
            if room.is_empty() {
                self.vaults.remove(vault);
            }
            return Ok(None);
        };
        if existing.is_none() && room.len() >= MAX_PARTICIPANTS {
            return Err(LiveError::Full);
        }
        let since = match existing {
            Some(e) if e.presence.note == note => e.presence.since,
            _ => since_ms,
        };
        let presence = Presence {
            participant: request.participant.clone(),
            actor: request.actor,
            note,
            since,
            editor: request.editor,
        };
        room.insert(
            request.participant,
            Entry {
                presence: presence.clone(),
                seen: now,
            },
        );
        Ok(Some(presence))
    }

    /// Whether a participant's presence differs from `presence` (or is missing).
    #[must_use]
    pub fn differs(&self, vault: &str, participant: &str, presence: Option<&Presence>) -> bool {
        let now = self
            .vaults
            .get(vault)
            .and_then(|r| r.get(participant))
            .map(|e| &e.presence);
        now != presence
    }

    /// Takes another replica's word for a presence (`None`: it left). Whether it changed.
    pub fn replicate(
        &mut self,
        vault: &str,
        participant: &str,
        presence: Option<Presence>,
        now: Instant,
    ) -> bool {
        let changed = self.differs(vault, participant, presence.as_ref());
        match presence {
            Some(p) => {
                let room = self.vaults.entry(vault.to_owned()).or_default();
                if room.contains_key(participant) || room.len() < MAX_PARTICIPANTS {
                    room.insert(
                        participant.to_owned(),
                        Entry {
                            presence: p,
                            seen: now,
                        },
                    );
                } else {
                    return false;
                }
            }
            None => {
                self.remove(vault, participant);
            }
        }
        changed
    }

    /// Removes a participant; whether it was there.
    pub fn remove(&mut self, vault: &str, participant: &str) -> bool {
        let Some(room) = self.vaults.get_mut(vault) else {
            return false;
        };
        let was = room.remove(participant).is_some();
        if room.is_empty() {
            self.vaults.remove(vault);
        }
        was
    }

    /// Drops every presence not repeated since `now - expires` ([`EXPIRES`] unless configured
    /// otherwise): the vaults that changed.
    pub fn expire(&mut self, now: Instant, expires: Duration) -> Vec<(String, Vec<String>)> {
        let mut changed = Vec::new();
        for (vault, room) in &mut self.vaults {
            let gone: Vec<String> = room
                .iter()
                .filter(|(_, e)| now.saturating_duration_since(e.seen) >= expires)
                .map(|(p, _)| p.clone())
                .collect();
            for p in &gone {
                room.remove(p);
            }
            if !gone.is_empty() {
                changed.push((vault.clone(), gone));
            }
        }
        self.vaults.retain(|_, room| !room.is_empty());
        changed
    }

    /// Every presence in the vault, by note, then by when it was opened.
    #[must_use]
    pub fn snapshot(&self, vault: &str) -> Vec<Presence> {
        let mut all: Vec<Presence> = self
            .vaults
            .get(vault)
            .map_or_default(|r| r.values().map(|e| e.presence.clone()).collect());
        all.sort_by(|a, b| {
            (a.note.as_str(), a.since, a.participant.as_str()).cmp(&(
                b.note.as_str(),
                b.since,
                b.participant.as_str(),
            ))
        });
        all
    }

    /// Whether `participant` is in `vault` as `actor` with `note` open, as an editor: the only
    /// participants a relay comes from and goes to (R-3.9.16).
    #[must_use]
    pub fn in_session(
        &self,
        vault: &str,
        participant: &str,
        note: &str,
        actor: Option<&str>,
    ) -> bool {
        self.vaults
            .get(vault)
            .and_then(|r| r.get(participant))
            .is_some_and(|e| {
                e.presence.note == note
                    && e.presence.editor
                    && actor.is_none_or(|a| e.presence.actor == a)
            })
    }

    /// The person a participant belongs to, if it is present.
    #[must_use]
    pub fn owner(&self, vault: &str, participant: &str) -> Option<&str> {
        self.vaults
            .get(vault)
            .and_then(|r| r.get(participant))
            .map(|e| e.presence.actor.as_str())
    }

    /// A live event stream opened for the participant by `actor`.
    ///
    /// # Errors
    /// [`LiveError::NotYours`] when the participant is present as another person's: a stream
    /// under someone else's participant would hear their relay (R-3.9.16).
    pub fn stream_opened(
        &mut self,
        vault: &str,
        participant: &str,
        actor: &str,
    ) -> Result<(), LiveError> {
        if self.owner(vault, participant).is_some_and(|o| o != actor) {
            return Err(LiveError::NotYours);
        }
        *self
            .streams
            .entry((vault.to_owned(), participant.to_owned(), actor.to_owned()))
            .or_default() += 1;
        Ok(())
    }

    /// A live event stream `actor` opened for the participant closed: whether it was the
    /// participant's last one here and the participant is `actor`'s, after which its presence is
    /// gone (a lost connection ends a session, R-3.9.17). Another person's stream never ends it.
    pub fn stream_closed(&mut self, vault: &str, participant: &str, actor: &str) -> bool {
        let key = (vault.to_owned(), participant.to_owned(), actor.to_owned());
        let Some(n) = self.streams.get_mut(&key) else {
            return false;
        };
        *n = n.saturating_sub(1);
        if *n > 0 {
            return false;
        }
        self.streams.remove(&key);
        self.owner(vault, participant).is_none_or(|o| o == actor)
    }

    /// Whether the participant's owner has a live event stream for it open here: then another
    /// replica's word that it left (its stale stream there closing late) does not end it.
    #[must_use]
    pub fn has_stream(&self, vault: &str, participant: &str) -> bool {
        self.owner(vault, participant).is_some_and(|owner| {
            self.streams
                .contains_key(&(vault.to_owned(), participant.to_owned(), owner.to_owned()))
        })
    }
}

/// What replicas tell each other on [`crate::db::LIVE_CHANNEL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Wire {
    /// A participant's presence, repeated with each heartbeat.
    Presence {
        /// The vault.
        vault: String,
        /// The presence.
        presence: Presence,
    },
    /// A participant left.
    Left {
        /// The vault.
        vault: String,
        /// The participant.
        participant: String,
    },
    /// A relayed session message.
    Relay {
        /// The vault.
        vault: String,
        /// The note.
        note: String,
        /// The participant it comes from.
        from: String,
        /// The message (base64), passed on unread.
        data: String,
    },
}

/// The largest index at most `at` that is a char boundary of `s`.
fn boundary(s: &str, mut at: usize) -> usize {
    at = at.min(s.len());
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The notification payloads that carry `message` from replica `instance`: `m <instance>
/// <message>` when it fits in [`NOTIFY_BYTES`], else parts `c <instance> <id> <i> <n> <part>`, each
/// within it, cut only between characters.
#[must_use]
pub fn notify_payloads(instance: &str, id: &str, message: &str) -> Vec<String> {
    let whole = format!("m {instance} {message}");
    if whole.len() <= NOTIFY_BYTES {
        return vec![whole];
    }
    // Room for the header with the widest index and count.
    let room = NOTIFY_BYTES - (instance.len() + id.len() + 32);
    let mut parts = Vec::new();
    let mut rest = message;
    while !rest.is_empty() {
        let cut = boundary(rest, room).max(rest.chars().next().map_or(0, char::len_utf8));
        let (part, after) = rest.split_at(cut);
        parts.push(part);
        rest = after;
    }
    let n = parts.len();
    parts
        .into_iter()
        .enumerate()
        .map(|(i, part)| format!("c {instance} {id} {i} {n} {part}"))
        .collect()
}

/// The parts of one cut message received so far, and when its first came.
type Waiting = (Vec<Option<String>>, Instant);

/// Cut messages from other replicas (by replica and message id), waiting for their remaining parts.
#[derive(Debug, Default)]
pub struct Parts {
    pending: HashMap<(String, String), Waiting>,
}

/// A notification read: the replica it came from and the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notified {
    /// The replica that sent it.
    pub instance: String,
    /// The message (JSON).
    pub message: String,
}

impl Parts {
    /// Reads one notification: the whole message once it is complete, `None` while parts are
    /// missing or for a payload in another shape.
    pub fn take(&mut self, payload: &str, now: Instant) -> Option<Notified> {
        self.pending
            .retain(|_, (_, at)| now.saturating_duration_since(*at) < PARTS_WAIT);
        if let Some(rest) = payload.strip_prefix("m ") {
            let (instance, message) = rest.split_once(' ')?;
            return Some(Notified {
                instance: instance.to_owned(),
                message: message.to_owned(),
            });
        }
        let rest = payload.strip_prefix("c ")?;
        let mut head = rest.splitn(5, ' ');
        let (instance, id, i, n, part) = (
            head.next()?,
            head.next()?,
            head.next()?.parse::<usize>().ok()?,
            head.next()?.parse::<usize>().ok()?,
            head.next()?,
        );
        // At most the parts of the largest relay request (its JSON escapes a byte at most 6-fold).
        if n == 0 || i >= n || n > RELAY_BODY_LIMIT * 6 / (NOTIFY_BYTES / 2) {
            return None;
        }
        let key = (instance.to_owned(), id.to_owned());
        if !self.pending.contains_key(&key) && self.pending.len() >= PARTS_PENDING {
            return None;
        }
        let (slots, _) = self
            .pending
            .entry(key.clone())
            .or_insert_with(|| (vec![None; n], now));
        if slots.len() != n {
            return None;
        }
        slots[i] = Some(part.to_owned());
        if slots.iter().any(Option::is_none) {
            return None;
        }
        let (slots, _) = self.pending.remove(&key)?;
        Some(Notified {
            instance: key.0,
            message: slots.into_iter().flatten().collect(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    const V: &str = "0123456789abcdef0123456789abcdef";
    const P1: &str = "participant-one-1";
    const P2: &str = "participant-two-2";

    fn ask(participant: &str, actor: &str, note: Option<&str>) -> Announce {
        Announce {
            participant: participant.to_owned(),
            actor: actor.to_owned(),
            note: note.map(str::to_owned),
            editor: true,
        }
    }

    #[test]
    fn participant_ids_notes_and_data_are_checked() {
        assert!(valid_participant("abcdefghijklmnop"));
        assert!(!valid_participant("short"));
        assert!(!valid_participant("abcdefghijklmnop!"));
        assert!(!valid_participant(&"a".repeat(65)));
        assert!(valid_note("Plan.md"));
        assert!(!valid_note(""));
        assert!(!valid_note("a\nb.md"));
        assert!(!valid_note(&"a".repeat(MAX_NOTE_BYTES + 1)));
        assert!(valid_data("AAEC+/=="));
        assert!(!valid_data(""));
        assert!(!valid_data("a\nb"));
        assert!(!valid_data("{\"a\":1}"));
    }

    // R-3.9.15: a heartbeat keeps when the note was opened; opening another note starts again.
    #[test]
    fn a_heartbeat_keeps_since_and_another_note_starts_again() {
        let t0 = Instant::now();
        let mut rooms = Rooms::default();
        let first = rooms
            .announce(V, ask(P1, "user:a", Some("a.md")), 100, t0)
            .unwrap();
        assert_eq!(first.unwrap().since, 100);
        let again = rooms
            .announce(V, ask(P1, "user:a", Some("a.md")), 200, t0)
            .unwrap();
        assert_eq!(again.unwrap().since, 100);
        let other = rooms
            .announce(V, ask(P1, "user:a", Some("b.md")), 300, t0)
            .unwrap();
        assert_eq!(other.unwrap().since, 300);
        assert_eq!(rooms.snapshot(V).len(), 1);
        assert_eq!(
            rooms.announce(V, ask(P1, "user:a", None), 400, t0),
            Ok(None)
        );
        assert_eq!(rooms.snapshot(V), Vec::<Presence>::new());
    }

    // R-3.9.15: a participant is its first announcer's; nobody else moves or ends it.
    #[test]
    fn a_participant_is_its_announcer_s() {
        let t0 = Instant::now();
        let mut rooms = Rooms::default();
        rooms
            .announce(V, ask(P1, "user:a", Some("a.md")), 1, t0)
            .unwrap();
        assert_eq!(
            rooms.announce(V, ask(P1, "user:b", Some("b.md")), 2, t0),
            Err(LiveError::NotYours)
        );
        assert_eq!(
            rooms.announce(V, ask(P1, "user:b", None), 2, t0),
            Err(LiveError::NotYours)
        );
        assert_eq!(rooms.owner(V, P1), Some("user:a"));
    }

    #[test]
    fn a_vault_takes_at_most_its_participants() {
        let t0 = Instant::now();
        let mut rooms = Rooms::default();
        for i in 0..MAX_PARTICIPANTS {
            rooms
                .announce(
                    V,
                    ask(&format!("participant-{i:08}"), "user:a", Some("a.md")),
                    1,
                    t0,
                )
                .unwrap();
        }
        assert_eq!(
            rooms.announce(V, ask(P1, "user:a", Some("a.md")), 1, t0),
            Err(LiveError::Full)
        );
        // Another vault is not full.
        assert!(
            rooms
                .announce("other", ask(P1, "user:a", Some("a.md")), 1, t0)
                .is_ok()
        );
    }

    // R-3.9.15: a presence not repeated within EXPIRES is gone.
    #[test]
    fn presence_expires_without_heartbeats() {
        let t0 = Instant::now();
        let mut rooms = Rooms::default();
        rooms
            .announce(V, ask(P1, "user:a", Some("a.md")), 1, t0)
            .unwrap();
        rooms
            .announce(
                V,
                ask(P2, "user:b", Some("a.md")),
                2,
                t0 + Duration::from_secs(30),
            )
            .unwrap();
        assert_eq!(
            rooms.expire(t0 + Duration::from_secs(44), EXPIRES),
            Vec::new()
        );
        let gone = rooms.expire(t0 + EXPIRES, EXPIRES);
        assert_eq!(gone, vec![(V.to_owned(), vec![P1.to_owned()])]);
        assert_eq!(rooms.snapshot(V).len(), 1);
        assert_eq!(rooms.expire(t0 + Duration::from_secs(80), EXPIRES).len(), 1);
        assert_eq!(rooms.snapshot(V), Vec::<Presence>::new());
    }

    // R-3.9.16: only editors with the note open take part in its relay.
    #[test]
    fn only_editors_with_the_note_open_are_in_its_session() {
        let t0 = Instant::now();
        let mut rooms = Rooms::default();
        rooms
            .announce(V, ask(P1, "user:a", Some("a.md")), 1, t0)
            .unwrap();
        let viewer = Announce {
            editor: false,
            ..ask(P2, "user:b", Some("a.md"))
        };
        rooms.announce(V, viewer, 2, t0).unwrap();
        assert!(rooms.in_session(V, P1, "a.md", Some("user:a")));
        assert!(!rooms.in_session(V, P1, "a.md", Some("user:b")));
        assert!(!rooms.in_session(V, P1, "b.md", None));
        assert!(!rooms.in_session(V, P2, "a.md", None));
        assert!(!rooms.in_session("other", P1, "a.md", None));
    }

    // R-3.9.17: presence ends with the participant's last live stream here.
    #[test]
    fn presence_ends_with_the_last_stream() {
        let mut rooms = Rooms::default();
        rooms.stream_opened(V, P1, "user:a").unwrap();
        rooms.stream_opened(V, P1, "user:a").unwrap();
        assert!(!rooms.stream_closed(V, P1, "user:a"));
        assert!(rooms.stream_closed(V, P1, "user:a"));
        assert!(!rooms.stream_closed(V, P1, "user:a"));
    }

    // R-3.9.16, R-3.9.17: a stream under another person's participant is refused while that
    // participant is present; one opened before it was announced never ends its presence.
    #[test]
    fn a_stream_is_its_opener_s_and_only_the_owner_s_keeps_the_presence() {
        let t0 = Instant::now();
        let mut rooms = Rooms::default();
        rooms.stream_opened(V, P1, "user:b").unwrap();
        rooms
            .announce(V, ask(P1, "user:a", Some("a.md")), 1, t0)
            .unwrap();
        assert_eq!(
            rooms.stream_opened(V, P1, "user:b"),
            Err(LiveError::NotYours)
        );
        assert!(!rooms.has_stream(V, P1), "only the owner's stream counts");
        rooms.stream_opened(V, P1, "user:a").unwrap();
        assert!(rooms.has_stream(V, P1));
        // The stranger's early stream closes: not the owner's, so the presence stays.
        assert!(!rooms.stream_closed(V, P1, "user:b"));
        assert!(rooms.has_stream(V, P1));
        assert!(rooms.stream_closed(V, P1, "user:a"));
        assert!(!rooms.has_stream(V, P1));
        assert!(!rooms.has_stream(V, P2));
    }

    #[test]
    fn replicated_presence_reports_changes_only() {
        let t0 = Instant::now();
        let mut rooms = Rooms::default();
        let p = Presence {
            participant: P1.to_owned(),
            actor: "user:a".to_owned(),
            note: "a.md".to_owned(),
            since: 5,
            editor: true,
        };
        assert!(rooms.replicate(V, P1, Some(p.clone()), t0));
        assert!(!rooms.replicate(V, P1, Some(p), t0));
        assert!(rooms.replicate(V, P1, None, t0));
        assert!(!rooms.replicate(V, P1, None, t0));
    }

    #[test]
    fn the_snapshot_orders_by_note_then_opening() {
        let t0 = Instant::now();
        let mut rooms = Rooms::default();
        rooms
            .announce(V, ask(P2, "user:b", Some("a.md")), 1, t0)
            .unwrap();
        rooms
            .announce(V, ask(P1, "user:a", Some("a.md")), 2, t0)
            .unwrap();
        rooms
            .announce(V, ask("participant-zero-0", "user:c", Some("0.md")), 9, t0)
            .unwrap();
        let order: Vec<_> = rooms
            .snapshot(V)
            .into_iter()
            .map(|p| p.participant)
            .collect();
        assert_eq!(order, ["participant-zero-0", P2, P1]);
    }

    #[test]
    fn a_wire_message_round_trips() {
        let wire = Wire::Relay {
            vault: V.to_owned(),
            note: "a.md".to_owned(),
            from: P1.to_owned(),
            data: "AAE=".to_owned(),
        };
        let text = serde_json::to_string(&wire).unwrap();
        assert_eq!(serde_json::from_str::<Wire>(&text).unwrap(), wire);
    }

    #[test]
    fn foreign_payloads_are_ignored() {
        let mut parts = Parts::default();
        let t0 = Instant::now();
        assert_eq!(parts.take("v 1 x", t0), None);
        assert_eq!(parts.take("c a b 5 2 x", t0), None);
        assert_eq!(parts.take("c a b 0 0 x", t0), None);
        assert_eq!(parts.take("c a b x 2 x", t0), None);
    }

    #[test]
    fn parts_wait_only_so_long() {
        let mut parts = Parts::default();
        let t0 = Instant::now();
        let payloads = notify_payloads("one", "m1", &"x".repeat(NOTIFY_BYTES * 2));
        assert_eq!(payloads.len(), 3);
        assert_eq!(parts.take(&payloads[0], t0), None);
        assert_eq!(parts.take(&payloads[1], t0), None);
        // The rest comes too late: the message is dropped, and its last part alone is nothing.
        assert_eq!(parts.take(&payloads[2], t0 + PARTS_WAIT), None);
    }

    proptest! {
        /// Any message, cut into notifications, each within the limit, comes back whole in any
        /// order of its parts.
        #[test]
        fn cut_messages_come_back_whole(
            message in "\\PC{0,30000}",
            seed in any::<u64>(),
        ) {
            let payloads = notify_payloads("replica-1", "msg-1", &message);
            for p in &payloads {
                prop_assert!(p.len() <= NOTIFY_BYTES, "{} bytes", p.len());
            }
            let mut order: Vec<usize> = (0..payloads.len()).collect();
            // A permutation from the seed.
            let mut s = seed;
            for i in (1..order.len()).rev() {
                s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let j = usize::try_from(s >> 33).unwrap() % (i + 1);
                order.swap(i, j);
            }
            let mut parts = Parts::default();
            let now = Instant::now();
            let mut got = None;
            for (k, &i) in order.iter().enumerate() {
                let taken = parts.take(&payloads[i], now);
                if k + 1 < order.len() {
                    prop_assert!(taken.is_none());
                } else {
                    got = taken;
                }
            }
            let got = got.unwrap();
            prop_assert_eq!(got.instance, "replica-1");
            prop_assert_eq!(got.message, message);
        }
    }
}
