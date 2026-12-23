// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local agents on a synced vault (docs/proposals/app-sync.md §3.17, §Q22 (a); R-3.4.27,
//! R-3.9.14): a device vouches for its agents.
//!
//! - [`pushed_actor`] is the one rule for the actor a push states and the actor it is recorded
//!   under, which `allmend-server` and [`super::MemoryServer`] both apply (E2).
//! - [`SyncClient::attribute`] decides, for each local change a round pushes, whether it is one
//!   agent's work: every local write from the file's base to the file as it is now was that
//!   agent's (history's records chain from one to the other). Anything else, a person's edit
//!   among them included, is pushed as the device's own (the caller's), never as an agent's.

use std::collections::HashMap;

use crate::history::{Actor as LocalActor, ChangeFilter, ChangeRecord};
use crate::vault::ContentHash;

use super::client::{SyncClient, SyncError};
use super::wire::{Actor, ActorKind, DeviceId, Op};

/// Why the actor a push states is refused (422 `validation_failed` on `actor`, R-3.9.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ActorRefusal {
    /// `agent:<name>` whose name is not an agent's name (R-3.3.8: 1 to 128 bytes, no whitespace
    /// or control characters).
    #[error("{}", self.detail())]
    NotAnAgentName,
    /// A `user:` or `device:` actor other than the caller's own, an agent token stating another
    /// agent, or an agent stated by a caller that is not a device.
    #[error("{}", self.detail())]
    NotYours,
}

impl ActorRefusal {
    /// The refusal in words, for its message and the API's `detail` (one text per rule).
    #[must_use]
    pub fn detail(self) -> &'static str {
        match self {
            Self::NotAnAgentName => {
                "an agent's name is 1 to 128 bytes without whitespace or control characters"
            }
            Self::NotYours => {
                "a push may state only its own actor, or an agent its device vouches for"
            }
        }
    }
}

/// The actor a push is recorded under (R-3.9.8, R-3.9.14): the caller's own (`caller`, with
/// the device its token belongs to) when the push states none or states the caller itself (its
/// user, or its own device); for a caller on a device, the `agent:<name>` it states, which the
/// device vouches for, recorded with that device. An agent token stating its own name in any
/// letter case (R-3.3.88) is recorded under the token's name.
///
/// # Errors
/// [`ActorRefusal`] for anything else.
pub fn pushed_actor(
    caller: &Actor,
    device: Option<&DeviceId>,
    stated: Option<&Actor>,
) -> Result<Actor, ActorRefusal> {
    let Some(stated) = stated else {
        return Ok(caller.clone());
    };
    if stated == caller {
        return Ok(caller.clone());
    }
    match (stated.kind(), caller.kind(), device) {
        // A device's own actor is the caller's.
        (ActorKind::Device, ActorKind::User | ActorKind::Device, Some(device))
            if stated.id() == device.as_str() =>
        {
            Ok(caller.clone())
        }
        (ActorKind::Agent, ActorKind::User | ActorKind::Device, Some(_)) => {
            if LocalActor::agent(stated.id()).is_err() {
                return Err(ActorRefusal::NotAnAgentName);
            }
            Ok(stated.clone())
        }
        (ActorKind::Agent, ActorKind::Agent, _)
            if crate::model::fold::eq_folded(stated.id(), caller.id()) =>
        {
            Ok(caller.clone())
        }
        _ => Err(ActorRefusal::NotYours),
    }
}

/// Where the look back through history starts and where it must arrive: a path and its content
/// (`None`: no file there).
type Point<'a> = (&'a str, Option<ContentHash>);

impl SyncClient {
    /// For each op, the agent it is pushed as (`agent:<name>`), or `None` for the caller's own
    /// (R-3.9.14): an op is an agent's when every local write that took the file from its base
    /// to what the op pushes was that one agent's (its name's letter case folded, R-3.3.88), as
    /// history recorded them. A file a person, the app, the CLI or an outside program also
    /// changed since its base is the device's, as is any file history cannot account for.
    ///
    /// # Errors
    /// History cannot be read.
    pub(super) fn attribute(&self, ops: &[Op]) -> Result<Vec<Option<Actor>>, SyncError> {
        if ops.is_empty() {
            return Ok(Vec::new());
        }
        // Read under the vault's write lock: a write swaps its file in and appends its record
        // under that one lock, so a file the listing already found with its new content has its
        // record by the time the lock is ours (a write from another process included).
        let mut records = Vec::new();
        self.vault()
            .fs()
            .with_lock(&mut || {
                records = self.vault().history().list(&ChangeFilter::default())?;
                Ok(())
            })
            .map_err(crate::vault::VaultError::Fs)?;
        if !records
            .iter()
            .any(|r| matches!(r.actor, LocalActor::Agent(_)))
        {
            return Ok(vec![None; ops.len()]);
        }
        let mut by_path: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, record) in records.iter().enumerate() {
            by_path.entry(record.path.as_str()).or_default().push(i);
        }
        Ok(ops
            .iter()
            .map(|op| {
                let (start, origin) = match op {
                    Op::Put {
                        path,
                        hash,
                        base_hash,
                    } => ((path.as_str(), Some(*hash)), (path.as_str(), *base_hash)),
                    Op::Delete { path, base_hash } => {
                        ((path.as_str(), None), (path.as_str(), Some(*base_hash)))
                    }
                    Op::Rename {
                        from,
                        to,
                        base_hash,
                    } => (
                        (to.as_str(), Some(*base_hash)),
                        (from.as_str(), Some(*base_hash)),
                    ),
                };
                chain_agent(&records, &by_path, start, origin)
                    .and_then(|name| Actor::new(ActorKind::Agent, &name).ok())
            })
            .collect())
    }
}

/// The agent whose writes alone lead from `origin` to `start`, looking back from the newest
/// record: each step takes the newest record (older than the last one taken) that left the
/// path with the content looked for, and goes on from what it found there (across a rename to
/// the path it came from). `None` when a step finds no record or another actor's, or a
/// record compaction merged (R-3.3.12): it carries only its last writer's actor, so it cannot
/// vouch that the agent made every change it stands for.
fn chain_agent(
    records: &[ChangeRecord],
    by_path: &HashMap<&str, Vec<usize>>,
    start: Point<'_>,
    origin: Point<'_>,
) -> Option<String> {
    let (mut path, mut content) = start;
    let mut older_than = records.len();
    let mut agent: Option<&str> = None;
    while (path, content) != origin {
        let index = by_path
            .get(path)?
            .iter()
            .rev()
            .copied()
            .find(|&i| i < older_than && records.get(i).is_some_and(|r| r.after == content))?;
        let record = records.get(index)?;
        if record.merged > 0 {
            return None;
        }
        let LocalActor::Agent(name) = &record.actor else {
            return None;
        };
        match agent {
            Some(first) if !crate::model::fold::eq_folded(first, name) => return None,
            Some(_) => {}
            None => agent = Some(name),
        }
        content = record.before;
        if let Some(from) = &record.from {
            path = from.as_str();
        }
        older_than = index;
    }
    agent.map(str::to_owned)
}

/// `ops` and their actors (from [`SyncClient::attribute`]) ordered so that each actor's ops
/// are together: renames, then deletes, then puts as before (a path a rename or delete frees
/// is free before a put needs it), and within each of those the actors in the order they first
/// appear, each keeping its ops' order. With one actor nothing moves.
pub(super) fn group_by_actor(
    ops: Vec<Op>,
    actors: Vec<Option<Actor>>,
) -> (Vec<Op>, Vec<Option<Actor>>) {
    let mut order: Vec<Option<Actor>> = Vec::new();
    for actor in &actors {
        if !order.contains(actor) {
            order.push(actor.clone());
        }
    }
    if order.len() <= 1 {
        return (ops, actors);
    }
    let class = |op: &Op| match op {
        Op::Rename { .. } => 0,
        Op::Delete { .. } => 1,
        Op::Put { .. } => 2,
    };
    let mut paired: Vec<(Op, Option<Actor>)> = ops.into_iter().zip(actors).collect();
    paired.sort_by_key(|(op, actor)| {
        (
            class(op),
            order.iter().position(|a| a == actor).unwrap_or(0),
        )
    });
    paired.into_iter().unzip()
}

/// `ops` and their actors without those of the actors in `held` (R-3.4.36: a local agent whose
/// own token the round's push refused): their changes wait for a later round, never pushed as
/// anyone else's. Nothing else moves.
pub(super) fn hold_back(
    ops: Vec<Op>,
    actors: Vec<Option<Actor>>,
    held: &[Option<Actor>],
) -> (Vec<Op>, Vec<Option<Actor>>) {
    if held.is_empty() {
        return (ops, actors);
    }
    ops.into_iter()
        .zip(actors)
        .filter(|(_, actor)| !held.contains(actor))
        .unzip()
}

/// How many of the first ops share the first one's actor.
pub(super) fn same_actor_run(actors: &[Option<Actor>]) -> usize {
    actors
        .first()
        .map_or(0, |first| actors.iter().take_while(|a| *a == first).count())
}

/// The one actor all of `actors` share, or `None` (the caller's own) when they differ.
pub(super) fn common_actor(actors: &[Option<Actor>]) -> Option<Actor> {
    let first = actors.first()?.clone();
    actors
        .iter()
        .all(|a| *a == first)
        .then_some(first)
        .flatten()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn a(s: &str) -> Actor {
        s.parse().unwrap()
    }

    fn d(s: &str) -> DeviceId {
        s.parse().unwrap()
    }

    // R-3.9.14: a refusal's message is its detail, the one text the API sends too.
    #[test]
    fn a_refusal_says_its_detail() {
        for refusal in [ActorRefusal::NotAnAgentName, ActorRefusal::NotYours] {
            assert_eq!(refusal.to_string(), refusal.detail());
        }
        assert!(
            ActorRefusal::NotAnAgentName
                .detail()
                .contains("1 to 128 bytes")
        );
    }

    #[test]
    fn r_3_9_14_a_device_vouches_for_its_agents() {
        let user = a("user:u1");
        let laptop = d("laptop");
        let on = |stated: Option<&str>| pushed_actor(&user, Some(&laptop), stated.map(a).as_ref());
        assert_eq!(on(None), Ok(user.clone()));
        assert_eq!(on(Some("user:u1")), Ok(user.clone()));
        assert_eq!(on(Some("device:laptop")), Ok(user.clone()));
        assert_eq!(on(Some("agent:claude")), Ok(a("agent:claude")));
        assert_eq!(on(Some("agent:Claude.Code")), Ok(a("agent:Claude.Code")));
        // Only its own user and device; an agent's name as R-3.3.8 has it.
        assert_eq!(on(Some("user:u2")), Err(ActorRefusal::NotYours));
        assert_eq!(on(Some("device:phone")), Err(ActorRefusal::NotYours));
        assert_eq!(on(Some("agent:a b")), Err(ActorRefusal::NotAnAgentName));
        let long = format!("agent:{}", "x".repeat(129));
        assert_eq!(on(Some(&long)), Err(ActorRefusal::NotAnAgentName));
        // A caller without a device vouches for nobody.
        assert_eq!(
            pushed_actor(&user, None, Some(&a("agent:claude"))),
            Err(ActorRefusal::NotYours)
        );
    }

    #[test]
    fn r_3_9_14_an_agent_token_states_only_itself() {
        let token = a("agent:Claude");
        assert_eq!(pushed_actor(&token, None, None), Ok(token.clone()));
        assert_eq!(
            pushed_actor(&token, None, Some(&a("agent:claude"))),
            Ok(token.clone())
        );
        for other in ["agent:codex", "user:u1", "device:laptop"] {
            assert_eq!(
                pushed_actor(&token, None, Some(&a(other))),
                Err(ActorRefusal::NotYours),
                "{other}"
            );
        }
    }

    proptest! {
        // R-3.9.14: whatever a push states, it is recorded as its caller or as an agent, never
        // as another person or device.
        #[test]
        fn never_another_person_or_device(kind in 0..3u8, id in "[a-z0-9:. -]{1,12}") {
            let user = a("user:u1");
            let prefix = ["user", "device", "agent"][usize::from(kind)];
            let Ok(stated) = format!("{prefix}:{id}").parse::<Actor>() else {
                return Ok(());
            };
            if let Ok(recorded) = pushed_actor(&user, Some(&d("laptop")), Some(&stated)) {
                prop_assert!(recorded == user || recorded.kind() == ActorKind::Agent);
                if recorded.kind() == ActorKind::Agent {
                    prop_assert_eq!(recorded, stated);
                }
            }
        }

        // Grouping keeps every op with its actor, and each class's order within an actor.
        #[test]
        fn grouping_keeps_each_op_with_its_actor(mut picks in prop::collection::vec((0..3u8, 0..3u8), 0..20)) {
            // A listing's order: renames, then deletes, then puts.
            picks.sort_by_key(|(class, _)| *class);
            let hash = crate::vault::ContentHash::of(b"x");
            let ops: Vec<Op> = picks
                .iter()
                .enumerate()
                .map(|(i, (class, _))| {
                    let path = format!("f{i}.md").parse().unwrap();
                    match class {
                        0 => Op::Rename { from: format!("g{i}.md").parse().unwrap(), to: path, base_hash: hash },
                        1 => Op::Delete { path, base_hash: hash },
                        _ => Op::Put { path, hash, base_hash: None },
                    }
                })
                .collect();
            let actors: Vec<Option<Actor>> = picks
                .iter()
                .map(|(_, who)| (*who > 0).then(|| a(&format!("agent:a{who}"))))
                .collect();
            let (grouped, with) = group_by_actor(ops.clone(), actors.clone());
            let mut before: Vec<(Op, Option<Actor>)> = ops.into_iter().zip(actors).collect();
            let mut after: Vec<(Op, Option<Actor>)> = grouped.into_iter().zip(with).collect();
            let key = |(op, _): &(Op, Option<Actor>)| serde_json::to_string(op).unwrap();
            let class = |op: &Op| match op { Op::Rename { .. } => 0, Op::Delete { .. } => 1, Op::Put { .. } => 2 };
            // Renames, then deletes, then puts.
            prop_assert!(after.windows(2).all(|w| class(&w[0].0) <= class(&w[1].0)));
            // Each actor's ops of a class keep their order.
            for c in 0..3 {
                for who in 0..3u8 {
                    let pick = |v: &[(Op, Option<Actor>)]| -> Vec<String> {
                        v.iter()
                            .filter(|(op, actor)| class(op) == c && *actor == (who > 0).then(|| a(&format!("agent:a{who}"))))
                            .map(key)
                            .collect()
                    };
                    prop_assert_eq!(pick(&before), pick(&after));
                }
            }
            before.sort_by_key(key);
            after.sort_by_key(key);
            prop_assert_eq!(before, after);
        }
    }

    proptest! {
        // R-3.4.36: holding back a refused agent drops exactly its ops, keeps every other op
        // with its actor and in its order, and holds back nothing when no agent is held.
        #[test]
        fn holding_back_drops_only_the_held_actors_ops(
            picks in prop::collection::vec(0..4u8, 0..20),
            held_picks in prop::collection::vec(0..4u8, 0..3),
        ) {
            let who = |n: u8| (n > 0).then(|| a(&format!("agent:a{n}")));
            let hash = crate::vault::ContentHash::of(b"x");
            let ops: Vec<Op> = (0..picks.len())
                .map(|i| Op::Put { path: format!("f{i}.md").parse().unwrap(), hash, base_hash: None })
                .collect();
            let actors: Vec<Option<Actor>> = picks.iter().map(|n| who(*n)).collect();
            let held: Vec<Option<Actor>> = held_picks.iter().map(|n| who(*n)).collect();
            let (kept, with) = hold_back(ops.clone(), actors.clone(), &held);
            let expected: Vec<(Op, Option<Actor>)> = ops
                .into_iter()
                .zip(actors)
                .filter(|(_, actor)| !held.contains(actor))
                .collect();
            prop_assert_eq!(kept.into_iter().zip(with).collect::<Vec<_>>(), expected);
        }
    }

    #[test]
    fn nothing_is_held_back_without_a_refusal() {
        let ops = vec![Op::Delete {
            path: "a.md".parse().unwrap(),
            base_hash: crate::vault::ContentHash::of(b"x"),
        }];
        let actors = vec![Some(a("agent:claude"))];
        assert_eq!(
            hold_back(ops.clone(), actors.clone(), &[]),
            (ops.clone(), actors.clone())
        );
        assert_eq!(
            hold_back(ops, actors, &[Some(a("agent:claude"))]),
            (Vec::new(), Vec::new())
        );
    }

    #[test]
    fn runs_and_the_common_actor() {
        let claude = Some(a("agent:claude"));
        assert_eq!(same_actor_run(&[]), 0);
        assert_eq!(same_actor_run(&[claude.clone(), claude.clone(), None]), 2);
        assert_eq!(common_actor(&[claude.clone(), claude.clone()]), claude);
        assert_eq!(common_actor(&[claude.clone(), None]), None);
        assert_eq!(common_actor(&[]), None);
    }
}
