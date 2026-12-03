// SPDX-License-Identifier: AGPL-3.0-or-later
//! Authorisation: the one place where `allmend-server` decides who may do what in a vault
//! (docs/SPEC.md section 2, rules R-2.1 to R-2.8).
//!
//! [`decide`] is a pure function of the caller's standing in one vault and the action. Handlers
//! never compare roles themselves: they load the caller's [`Subject`] for the vault named in the
//! request, call [`authorize`], and pass the resulting [`Grant`] to the database functions. Every
//! database function that touches vault-scoped data takes a `Grant` and scopes its queries by the
//! grant's vault id, so a vault id from a request is never used unchecked. A `Grant` can only be
//! made here.

use serde::{Deserialize, Serialize};

use crate::ids::{UserId, VaultId};

/// A member's role in a vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Read only.
    Viewer,
    /// Read and write.
    Editor,
    /// Everything, including members, roles and the vault itself.
    Owner,
}

impl Role {
    /// Every role.
    pub const ALL: [Self; 3] = [Self::Owner, Self::Editor, Self::Viewer];

    /// The role as stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Editor => "editor",
            Self::Viewer => "viewer",
        }
    }

    /// Parses a stored role.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == s)
    }
}

/// The role an agent token carries: never owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentRole {
    /// Read tools only.
    Viewer,
    /// Read and write.
    Editor,
}

impl AgentRole {
    /// Every agent role.
    pub const ALL: [Self; 2] = [Self::Editor, Self::Viewer];

    /// The same permissions as a member role.
    #[must_use]
    pub const fn as_role(self) -> Role {
        match self {
            Self::Viewer => Role::Viewer,
            Self::Editor => Role::Editor,
        }
    }

    /// The role as stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.as_role().as_str()
    }

    /// Parses a stored agent role.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == s)
    }
}

/// The caller's standing in one vault, loaded for the vault the request names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    /// A signed-in user (a device token), with their role in the vault, if any.
    User {
        /// The user.
        id: UserId,
        /// Their role in this vault; `None` when they are not a member.
        role: Option<Role>,
    },
    /// An agent token.
    Agent {
        /// The role the token carries.
        role: AgentRole,
        /// Whether the vault is in the token's scope.
        in_scope: bool,
        /// The current role of the user who created the token in this vault; `None` when they
        /// are no longer a member.
        creator_role: Option<Role>,
    },
}

/// Something a caller wants to do in a vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Read files, views, history; see the vault and its members.
    Read,
    /// Write files, tasks, notes.
    Write,
    /// Undo a change in history.
    Undo,
    /// Export the vault.
    Export,
    /// Invite members, list and revoke invites.
    ManageInvites,
    /// Change a member's role.
    ChangeRole,
    /// Remove a member.
    RemoveMember,
    /// See a member's email address.
    SeeMemberEmails,
    /// Create an agent token with this role.
    CreateAgentToken(AgentRole),
    /// List the vault's agent tokens (each one is then filtered by [`Action::ViewAgentToken`]).
    ListAgentTokens,
    /// See an agent token created by this user.
    ViewAgentToken {
        /// Who created the token.
        created_by: UserId,
    },
    /// Revoke an agent token created by this user.
    RevokeAgentToken {
        /// Who created the token.
        created_by: UserId,
    },
    /// Rename the vault.
    Rename,
    /// Delete the vault.
    Delete,
    /// Join the vault through an invite. Only [`authorize_accept`] grants it; [`decide`] never
    /// does.
    AcceptInvite,
    /// Restore the vault after its deletion (R-3.8.12). Only [`authorize_restore`] grants it;
    /// [`decide`] never does, since a deleted vault has no members to decide on.
    Restore,
}

/// Why an action is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denied {
    /// The caller has no access to the vault at all; answered as "not found" so the vault's
    /// existence is not revealed (R-2.7).
    NotFound,
    /// The caller can see the vault but may not do this.
    Forbidden,
}

/// The outcome of [`decide`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Go ahead.
    Allow,
    /// Refused.
    Deny(Denied),
}

/// Decides whether `subject` may perform `action` in the vault (docs/SPEC.md section 2).
#[must_use]
pub fn decide(subject: &Subject, action: &Action) -> Decision {
    match subject {
        Subject::User { role: None, .. }
        | Subject::Agent {
            in_scope: false, ..
        }
        | Subject::Agent {
            creator_role: None, ..
        } => Decision::Deny(Denied::NotFound),
        Subject::User {
            id,
            role: Some(role),
        } => decide_member(id, *role, action),
        Subject::Agent {
            role,
            creator_role: Some(creator_role),
            in_scope: true,
        } => decide_agent((*role).as_role().min(*creator_role), action),
    }
}

fn allow_if(condition: bool) -> Decision {
    if condition {
        Decision::Allow
    } else {
        Decision::Deny(Denied::Forbidden)
    }
}

fn decide_member(user: &UserId, role: Role, action: &Action) -> Decision {
    use Action as A;
    let owner = role == Role::Owner;
    let writer = role >= Role::Editor;
    match action {
        // R-2.1
        A::Read => Decision::Allow,
        // R-2.2 write and undo; R-2.4 editors create tokens up to their own role (agent roles
        // never exceed editor); R-2.5 export.
        A::Write | A::Undo | A::CreateAgentToken(_) | A::ListAgentTokens | A::Export => {
            allow_if(writer)
        }
        // R-2.3 members and roles; R-2.5 rename and delete.
        A::ManageInvites
        | A::ChangeRole
        | A::RemoveMember
        | A::SeeMemberEmails
        | A::Rename
        | A::Delete => allow_if(owner),
        // R-2.4: owners any token, editors their own.
        A::ViewAgentToken { created_by } | A::RevokeAgentToken { created_by } => {
            allow_if(owner || (writer && created_by == user))
        }
        // Members cannot join again; outsiders join only through `authorize_accept`. A vault
        // is restored only through `authorize_restore`.
        A::AcceptInvite | A::Restore => Decision::Deny(Denied::Forbidden),
    }
}

/// R-2.6: an agent acts with its effective role, and never manages members, tokens or the vault.
fn decide_agent(effective: Role, action: &Action) -> Decision {
    match action {
        Action::Read => Decision::Allow,
        Action::Write | Action::Undo => allow_if(effective >= Role::Editor),
        _ => Decision::Deny(Denied::Forbidden),
    }
}

/// Permission to perform one action in one vault. Only [`authorize`] makes one; the database
/// functions for vault-scoped data take it and scope their queries by [`Grant::vault_id`].
#[derive(Debug)]
pub struct Grant {
    vault_id: VaultId,
    action: Action,
    /// The signed-in user the grant was decided for, so a transaction can decide again on the
    /// role it reads under the vault lock ([`Grant::recheck`]).
    user: Option<UserId>,
}

impl Grant {
    /// The vault the grant is for: the only vault id the database functions use.
    #[must_use]
    pub fn vault_id(&self) -> &VaultId {
        &self.vault_id
    }

    /// The action the grant permits.
    #[must_use]
    pub fn action(&self) -> &Action {
        &self.action
    }

    /// The user the grant was decided for, when it was a signed-in user.
    #[must_use]
    pub fn user(&self) -> Option<&UserId> {
        self.user.as_ref()
    }

    /// Decides again with the user's role as read inside a transaction that holds the vault's
    /// lock, so a role changed after the first decision cannot be used (R-2.3, R-2.8).
    ///
    /// # Errors
    /// The reason when the action is no longer allowed.
    pub fn recheck(&self, current_role: Option<Role>) -> Result<(), Denied> {
        let Some(id) = &self.user else { return Ok(()) };
        match decide(
            &Subject::User {
                id: id.clone(),
                role: current_role,
            },
            &self.action,
        ) {
            Decision::Allow => Ok(()),
            Decision::Deny(reason) => Err(reason),
        }
    }

    /// Whether this grant permits `action` (database functions check that they were handed the
    /// grant for their own action).
    #[must_use]
    pub fn permits(&self, action: &Action) -> bool {
        std::mem::discriminant(&self.action) == std::mem::discriminant(action)
    }
}

/// Decides, and on [`Decision::Allow`] returns the grant for that vault and action.
///
/// # Errors
/// The reason for the refusal.
pub fn authorize(subject: &Subject, vault_id: &VaultId, action: Action) -> Result<Grant, Denied> {
    match decide(subject, &action) {
        Decision::Allow => {
            let user = match subject {
                Subject::User { id, .. } => Some(id.clone()),
                Subject::Agent { .. } => None,
            };
            Ok(Grant {
                vault_id: vault_id.clone(),
                action,
                user,
            })
        }
        Decision::Deny(reason) => Err(reason),
    }
}

/// The facts about a deleted vault that decide whether a user may restore it (R-3.8.12).
#[derive(Debug, Clone)]
pub struct DeletedVaultFacts<'a> {
    /// The vault.
    pub vault_id: &'a VaultId,
    /// The user whose account the vault belongs to (R-3.8.15).
    pub account_owner: &'a UserId,
    /// When it was deleted (unix seconds).
    pub deleted_at: i64,
    /// Whether the purge of its data has begun.
    pub purge_started: bool,
}

/// Decides whether a signed-in user may restore a deleted vault: only its account owner, and
/// only before its purge, `keep_secs` after the deletion (R-3.8.12). Anyone else, and a vault
/// past that, is answered "not found", as for a vault that does not exist (R-2.7).
///
/// # Errors
/// [`Denied::NotFound`] when the vault may not be restored.
pub fn authorize_restore(
    vault: &DeletedVaultFacts<'_>,
    user: &UserId,
    now: i64,
    keep_secs: i64,
) -> Result<Grant, Denied> {
    if vault.account_owner != user
        || vault.purge_started
        || now >= vault.deleted_at.saturating_add(keep_secs)
    {
        return Err(Denied::NotFound);
    }
    Ok(Grant {
        vault_id: vault.vault_id.clone(),
        action: Action::Restore,
        user: Some(user.clone()),
    })
}

/// The facts about an invite that decide whether a user may accept it (R-3.8.8).
#[derive(Debug, Clone)]
pub struct InviteFacts<'a> {
    /// The vault the invite is for.
    pub vault_id: &'a VaultId,
    /// The invited address (normalised).
    pub email: &'a str,
    /// When it expires (unix seconds).
    pub expires_at: i64,
    /// Whether it was already accepted or revoked.
    pub closed: bool,
}

/// Why an invite cannot be accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InviteRefusal {
    /// Accepted or revoked already.
    Closed,
    /// Past its expiry.
    Expired,
    /// Signed in with another address than the one invited.
    WrongAccount,
    /// Already a member of the vault.
    AlreadyMember,
}

/// Decides whether a signed-in user may accept an invite, and returns the grant to add them to
/// the invite's vault (never a vault named in the request).
///
/// # Errors
/// Why the invite cannot be accepted.
pub fn authorize_accept(
    invite: &InviteFacts<'_>,
    user_email: &str,
    user_role: Option<Role>,
    now: i64,
) -> Result<Grant, InviteRefusal> {
    if invite.closed {
        Err(InviteRefusal::Closed)
    } else if now >= invite.expires_at {
        Err(InviteRefusal::Expired)
    } else if !crate::token::constant_time_eq(invite.email.as_bytes(), user_email.as_bytes()) {
        Err(InviteRefusal::WrongAccount)
    } else if user_role.is_some() {
        Err(InviteRefusal::AlreadyMember)
    } else {
        Ok(Grant {
            vault_id: invite.vault_id.clone(),
            action: Action::AcceptInvite,
            user: None,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn user(id: &UserId, role: Option<Role>) -> Subject {
        Subject::User {
            id: id.clone(),
            role,
        }
    }

    fn agent(role: AgentRole, creator_role: Option<Role>) -> Subject {
        Subject::Agent {
            role,
            in_scope: true,
            creator_role,
        }
    }

    const ALLOW: Decision = Decision::Allow;
    const FORBID: Decision = Decision::Deny(Denied::Forbidden);
    const HIDDEN: Decision = Decision::Deny(Denied::NotFound);

    /// The docs/SPEC.md section 2 table, row by row: (action, owner, editor, viewer, agent viewer,
    /// agent editor). `me` is the caller, `other` another user.
    fn table(me: &UserId, other: &UserId) -> Vec<(Action, [Decision; 5])> {
        use Action as A;
        vec![
            // R-2.1 Read all files, views, history
            (A::Read, [ALLOW, ALLOW, ALLOW, ALLOW, ALLOW]),
            // R-2.2 Write files, tasks, notes; undo
            (A::Write, [ALLOW, ALLOW, FORBID, FORBID, ALLOW]),
            (A::Undo, [ALLOW, ALLOW, FORBID, FORBID, ALLOW]),
            // R-2.3 Invite and remove members, change roles
            (A::ManageInvites, [ALLOW, FORBID, FORBID, FORBID, FORBID]),
            (A::ChangeRole, [ALLOW, FORBID, FORBID, FORBID, FORBID]),
            (A::RemoveMember, [ALLOW, FORBID, FORBID, FORBID, FORBID]),
            (A::SeeMemberEmails, [ALLOW, FORBID, FORBID, FORBID, FORBID]),
            // R-2.4 Create and revoke agent tokens: owner any, editor own tokens
            (
                A::CreateAgentToken(AgentRole::Editor),
                [ALLOW, ALLOW, FORBID, FORBID, FORBID],
            ),
            (
                A::CreateAgentToken(AgentRole::Viewer),
                [ALLOW, ALLOW, FORBID, FORBID, FORBID],
            ),
            (A::ListAgentTokens, [ALLOW, ALLOW, FORBID, FORBID, FORBID]),
            (
                A::RevokeAgentToken {
                    created_by: me.clone(),
                },
                [ALLOW, ALLOW, FORBID, FORBID, FORBID],
            ),
            (
                A::RevokeAgentToken {
                    created_by: other.clone(),
                },
                [ALLOW, FORBID, FORBID, FORBID, FORBID],
            ),
            (
                A::ViewAgentToken {
                    created_by: me.clone(),
                },
                [ALLOW, ALLOW, FORBID, FORBID, FORBID],
            ),
            (
                A::ViewAgentToken {
                    created_by: other.clone(),
                },
                [ALLOW, FORBID, FORBID, FORBID, FORBID],
            ),
            // R-2.5 Rename, delete (owner) or export (owner, editor) the vault
            (A::Rename, [ALLOW, FORBID, FORBID, FORBID, FORBID]),
            (A::Delete, [ALLOW, FORBID, FORBID, FORBID, FORBID]),
            (A::Export, [ALLOW, ALLOW, FORBID, FORBID, FORBID]),
            // R-3.8.8 Joining goes through an invite only
            (A::AcceptInvite, [FORBID, FORBID, FORBID, FORBID, FORBID]),
            // R-3.8.12 Restoring a deleted vault goes through `authorize_restore` only
            (A::Restore, [FORBID, FORBID, FORBID, FORBID, FORBID]),
        ]
    }

    /// Every action, so the table test fails when an action is added without a row.
    fn every_action_kind(me: &UserId) -> Vec<Action> {
        use Action as A;
        let all = vec![
            A::Read,
            A::Write,
            A::Undo,
            A::Export,
            A::ManageInvites,
            A::ChangeRole,
            A::RemoveMember,
            A::SeeMemberEmails,
            A::CreateAgentToken(AgentRole::Editor),
            A::ListAgentTokens,
            A::ViewAgentToken {
                created_by: me.clone(),
            },
            A::RevokeAgentToken {
                created_by: me.clone(),
            },
            A::Rename,
            A::Delete,
            A::AcceptInvite,
            A::Restore,
        ];
        // Exhaustiveness: this match stops compiling when a variant is added.
        for a in &all {
            match a {
                A::Read
                | A::Write
                | A::Undo
                | A::Export
                | A::ManageInvites
                | A::ChangeRole
                | A::RemoveMember
                | A::SeeMemberEmails
                | A::CreateAgentToken(_)
                | A::ListAgentTokens
                | A::ViewAgentToken { .. }
                | A::RevokeAgentToken { .. }
                | A::Rename
                | A::Delete
                | A::AcceptInvite
                | A::Restore => {}
            }
        }
        all
    }

    // R-2.1 R-2.2 R-2.3 R-2.4 R-2.5 R-2.6: every role × every action, as in the spec table.
    #[test]
    fn the_spec_table_holds_for_every_role_and_action() {
        let me = UserId::random();
        let other = UserId::random();
        let rows = table(&me, &other);
        for kind in every_action_kind(&me) {
            assert!(
                rows.iter()
                    .any(|(a, _)| std::mem::discriminant(a) == std::mem::discriminant(&kind)),
                "no table row for {kind:?}"
            );
        }
        for (action, expected) in &rows {
            let subjects = [
                user(&me, Some(Role::Owner)),
                user(&me, Some(Role::Editor)),
                user(&me, Some(Role::Viewer)),
                agent(AgentRole::Viewer, Some(Role::Owner)),
                agent(AgentRole::Editor, Some(Role::Owner)),
            ];
            for (subject, want) in subjects.iter().zip(expected) {
                assert_eq!(decide(subject, action), *want, "{subject:?} {action:?}");
            }
        }
    }

    // R-2.7: no access at all is "not found", for every action.
    #[test]
    fn outsiders_get_not_found_for_everything() {
        let me = UserId::random();
        for action in every_action_kind(&me) {
            assert_eq!(decide(&user(&me, None), &action), HIDDEN);
            assert_eq!(decide(&agent(AgentRole::Editor, None), &action), HIDDEN);
            let out_of_scope = Subject::Agent {
                role: AgentRole::Editor,
                in_scope: false,
                creator_role: Some(Role::Owner),
            };
            assert_eq!(decide(&out_of_scope, &action), HIDDEN);
        }
    }

    // R-2.6: an agent token never acts above its creator's current role.
    #[test]
    fn agent_tokens_are_capped_by_their_creators_role() {
        let editor_token_of_viewer = agent(AgentRole::Editor, Some(Role::Viewer));
        assert_eq!(decide(&editor_token_of_viewer, &Action::Read), ALLOW);
        assert_eq!(decide(&editor_token_of_viewer, &Action::Write), FORBID);
        let editor_token_of_editor = agent(AgentRole::Editor, Some(Role::Editor));
        assert_eq!(decide(&editor_token_of_editor, &Action::Write), ALLOW);
    }

    #[test]
    fn grants_carry_the_vault_and_action() {
        let me = UserId::random();
        let vault = VaultId::random();
        let grant = authorize(&user(&me, Some(Role::Owner)), &vault, Action::Rename).unwrap();
        assert_eq!(grant.vault_id(), &vault);
        assert_eq!(grant.action(), &Action::Rename);
        assert!(grant.permits(&Action::Rename));
        assert!(!grant.permits(&Action::Delete));
        assert_eq!(grant.user(), Some(&me));
        // A role changed after the decision is caught by the re-check.
        assert_eq!(grant.recheck(Some(Role::Owner)), Ok(()));
        assert_eq!(grant.recheck(Some(Role::Editor)), Err(Denied::Forbidden));
        assert_eq!(grant.recheck(None), Err(Denied::NotFound));
        let agent_grant = authorize(
            &agent(AgentRole::Editor, Some(Role::Owner)),
            &vault,
            Action::Write,
        )
        .unwrap();
        assert_eq!(agent_grant.user(), None);
        assert_eq!(agent_grant.recheck(None), Ok(()));
        assert_eq!(
            authorize(&user(&me, Some(Role::Viewer)), &vault, Action::Rename).err(),
            Some(Denied::Forbidden)
        );
    }

    #[test]
    fn roles_round_trip_and_order() {
        for role in Role::ALL {
            assert_eq!(Role::parse(role.as_str()), Some(role));
        }
        for role in AgentRole::ALL {
            assert_eq!(AgentRole::parse(role.as_str()), Some(role));
        }
        assert_eq!(Role::parse("admin"), None);
        assert_eq!(AgentRole::parse("owner"), None);
        assert!(Role::Owner > Role::Editor && Role::Editor > Role::Viewer);
    }

    // R-3.8.12
    #[test]
    fn only_the_account_owner_restores_and_only_before_the_purge() {
        let vault = VaultId::random();
        let owner = UserId::random();
        let other = UserId::random();
        let day = 24 * 60 * 60;
        let facts = DeletedVaultFacts {
            vault_id: &vault,
            account_owner: &owner,
            deleted_at: 1_000,
            purge_started: false,
        };
        let grant = authorize_restore(&facts, &owner, 1_000 + 30 * day - 1, 30 * day).unwrap();
        assert_eq!(grant.vault_id(), &vault);
        assert!(grant.permits(&Action::Restore));
        assert_eq!(grant.user(), Some(&owner));
        // Not by anyone else, not at or after the purge's time, not once the purge began.
        assert_eq!(
            authorize_restore(&facts, &other, 1_001, 30 * day).err(),
            Some(Denied::NotFound)
        );
        assert_eq!(
            authorize_restore(&facts, &owner, 1_000 + 30 * day, 30 * day).err(),
            Some(Denied::NotFound)
        );
        let purging = DeletedVaultFacts {
            purge_started: true,
            ..facts.clone()
        };
        assert_eq!(
            authorize_restore(&purging, &owner, 1_001, 30 * day).err(),
            Some(Denied::NotFound)
        );
        // A grant decided for a member never restores.
        assert_eq!(
            authorize(&user(&owner, Some(Role::Owner)), &vault, Action::Restore).err(),
            Some(Denied::Forbidden)
        );
    }

    // R-3.8.8
    #[test]
    fn invites_are_accepted_only_open_unexpired_by_the_invited_address() {
        let vault = VaultId::random();
        let facts = InviteFacts {
            vault_id: &vault,
            email: "sam@example.com",
            expires_at: 100,
            closed: false,
        };
        let grant = authorize_accept(&facts, "sam@example.com", None, 99).unwrap();
        assert_eq!(grant.vault_id(), &vault);
        assert!(grant.permits(&Action::AcceptInvite));
        assert_eq!(
            authorize_accept(&facts, "sam@example.com", None, 100).err(),
            Some(InviteRefusal::Expired)
        );
        assert_eq!(
            authorize_accept(&facts, "kim@example.com", None, 1).err(),
            Some(InviteRefusal::WrongAccount)
        );
        assert_eq!(
            authorize_accept(&facts, "sam@example.com", Some(Role::Viewer), 1).err(),
            Some(InviteRefusal::AlreadyMember)
        );
        let closed = InviteFacts {
            closed: true,
            ..facts
        };
        assert_eq!(
            authorize_accept(&closed, "sam@example.com", None, 1).err(),
            Some(InviteRefusal::Closed)
        );
    }
}
