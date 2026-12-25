// SPDX-License-Identifier: AGPL-3.0-or-later
//! Invites to a vault (R-3.8.8).

use super::members::{Member, pick_handle};
use super::vaults::{Vault, role_from_str, vault_from_row};
use super::{
    Db, DbError, StoreError, commit_one, is_unique_violation, lock_and_recheck, lock_vault, quotas,
    require,
};
use crate::authz::{Action, Grant, Role};
use crate::email::Email;
use crate::handle::Handle;
use crate::ids::{InviteId, UserId, VaultId};
use crate::token::{self, Secret, TokenHash, TokenKind};

/// An invite (never its token).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    /// The invite's id.
    pub id: InviteId,
    /// The vault it is for.
    pub vault_id: VaultId,
    /// The invited address.
    pub email: Email,
    /// The role the invitee gets.
    pub role: Role,
    /// Who invited.
    pub created_by: UserId,
    /// When.
    pub created_at: i64,
    /// When it stops being valid.
    pub expires_at: i64,
    /// Whether it was accepted or revoked.
    pub closed: bool,
}

impl Invite {
    /// What decides whether a user may accept it (`authz::authorize_accept`).
    #[must_use]
    pub fn facts(&self) -> crate::authz::InviteFacts<'_> {
        crate::authz::InviteFacts {
            vault_id: &self.vault_id,
            email: self.email.as_str(),
            expires_at: self.expires_at,
            closed: self.closed,
        }
    }
}

type InviteRow = (String, String, String, String, String, i64, i64, i64);

/// The invite columns, as a literal so the queries stay static SQL.
macro_rules! invite_select {
    () => {
        "SELECT id, vault_id, email, role, created_by, created_at, expires_at, \
         CASE WHEN accepted_at IS NULL AND revoked_at IS NULL THEN 0 ELSE 1 END FROM invites"
    };
}

fn invite_from_row(
    (id, vault_id, email, role, created_by, created_at, expires_at, closed): InviteRow,
) -> Result<Invite, DbError> {
    Ok(Invite {
        id: InviteId::parse(&id).ok_or(DbError::Corrupt("invite id"))?,
        vault_id: VaultId::parse(&vault_id).ok_or(DbError::Corrupt("vault id"))?,
        email: Email::parse(&email).map_err(|_| DbError::Corrupt("email"))?,
        role: role_from_str(&role)?,
        created_by: UserId::parse(&created_by).ok_or(DbError::Corrupt("user id"))?,
        created_at,
        expires_at,
        closed: closed != 0,
    })
}

impl Db {
    /// Creates an invite to the grant's vault. An earlier invite for the same address that has
    /// expired is closed first; an open one makes this fail.
    ///
    /// # Errors
    /// [`StoreError::AlreadyMember`] when the address belongs to a member;
    /// [`StoreError::InvitePending`]; [`StoreError::NotFound`] if the vault was deleted meanwhile;
    /// [`StoreError::QuotaExceeded`] when the vault's members and open invites number
    /// `max_members` already (R-3.8.21); database failures.
    #[allow(clippy::too_many_arguments)] // one invite's facts, each a column
    pub async fn create_invite(
        &self,
        grant: &Grant,
        email: &Email,
        role: Role,
        created_by: &UserId,
        max_members: Option<u32>,
        now: i64,
        expires_at: i64,
    ) -> Result<(Secret, Invite), StoreError> {
        require(grant, &Action::ManageInvites)?;
        let vault = grant.vault_id().as_str();
        let mut tx = self.pool.begin().await?;
        lock_and_recheck(&mut tx, grant, now).await?;
        let member: Option<(String,)> = sqlx::query_as(
            "SELECT m.user_id FROM memberships m JOIN users u ON u.id = m.user_id WHERE m.vault_id = $1 AND u.email = $2",
        )
        .bind(vault)
        .bind(email.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        if member.is_some() {
            return Err(StoreError::AlreadyMember);
        }
        sqlx::query(
            "UPDATE invites SET revoked_at = $1 WHERE vault_id = $2 AND email = $3 \
             AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at <= $1",
        )
        .bind(now)
        .bind(vault)
        .bind(email.as_str())
        .execute(&mut *tx)
        .await?;
        // An open invite for the address holds its place already: it is pending, not over the
        // quota (the unique index below would say the same, but only after the count).
        let pending: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM invites WHERE vault_id = $1 AND email = $2 \
             AND accepted_at IS NULL AND revoked_at IS NULL",
        )
        .bind(vault)
        .bind(email.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        if pending.is_some() {
            return Err(StoreError::InvitePending);
        }
        quotas::members_left(&mut tx, vault, max_members, true, now).await?;
        let (secret, hash) = token::generate(TokenKind::Invite);
        let id = InviteId::random();
        let inserted = sqlx::query(
            "INSERT INTO invites (id, vault_id, email, role, token_hash, created_by, created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(id.as_str())
        .bind(vault)
        .bind(email.as_str())
        .bind(role.as_str())
        .bind(hash.to_hex())
        .bind(created_by.as_str())
        .bind(now)
        .bind(expires_at)
        .execute(&mut *tx)
        .await;
        match inserted {
            Ok(_) => {}
            Err(e) if is_unique_violation(&e) => return Err(StoreError::InvitePending),
            Err(e) => return Err(e.into()),
        }
        tx.commit().await?;
        let invite = Invite {
            id,
            vault_id: grant.vault_id().clone(),
            email: email.clone(),
            role,
            created_by: created_by.clone(),
            created_at: now,
            expires_at,
            closed: false,
        };
        Ok((secret, invite))
    }

    /// The grant's vault's open, unexpired invites, newest first.
    ///
    /// # Errors
    /// Database failures.
    pub async fn list_invites(&self, grant: &Grant, now: i64) -> Result<Vec<Invite>, DbError> {
        require(grant, &Action::ManageInvites)?;
        let rows: Vec<InviteRow> = sqlx::query_as(concat!(
            invite_select!(),
            " WHERE vault_id = $1 AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > $2 \
             ORDER BY created_at DESC, id"
        ))
        .bind(grant.vault_id().as_str())
        .bind(now)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(invite_from_row).collect()
    }

    /// Revokes an open invite of the grant's vault.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when the vault has no such open invite; database failures.
    pub async fn revoke_invite(
        &self,
        grant: &Grant,
        invite_id: &InviteId,
        now: i64,
    ) -> Result<(), StoreError> {
        require(grant, &Action::ManageInvites)?;
        let mut tx = self.pool.begin().await?;
        lock_and_recheck(&mut tx, grant, now).await?;
        let done = sqlx::query(
            "UPDATE invites SET revoked_at = $1 WHERE id = $2 AND vault_id = $3 \
             AND accepted_at IS NULL AND revoked_at IS NULL",
        )
        .bind(now)
        .bind(invite_id.as_str())
        .bind(grant.vault_id().as_str())
        .execute(&mut *tx)
        .await?;
        commit_one(tx, done.rows_affected()).await
    }

    /// The invite behind a presented invite token (the input to `authz::authorize_accept`);
    /// `None` when the token is unknown, its vault was deleted, or the account that sent it is
    /// disabled (R-3.8.23, assumed 2026-12-25, not confirmed: kept, it works again once the
    /// account is enabled).
    ///
    /// # Errors
    /// Database failures.
    pub async fn invite_by_token(&self, hash: &TokenHash) -> Result<Option<Invite>, DbError> {
        let row: Option<(String, InviteRow)> = sqlx::query_as::<_, (String, String, String, String, String, String, i64, i64, i64)>(
            "SELECT i.token_hash, i.id, i.vault_id, i.email, i.role, i.created_by, i.created_at, i.expires_at, \
             CASE WHEN i.accepted_at IS NULL AND i.revoked_at IS NULL THEN 0 ELSE 1 END \
             FROM invites i JOIN vaults v ON v.id = i.vault_id WHERE i.token_hash = $1 AND v.deleted_at IS NULL \
             AND EXISTS (SELECT 1 FROM users u WHERE u.id = i.created_by AND u.disabled_at IS NULL)",
        )
        .bind(hash.to_hex())
        .fetch_optional(&self.pool)
        .await?
        .map(|(h, a, b, c, d, e, f, g, closed)| (h, (a, b, c, d, e, f, g, closed)));
        match row {
            Some((stored, row)) if hash.matches_hex(&stored) => Ok(Some(invite_from_row(row)?)),
            _ => Ok(None),
        }
    }

    /// Accepts an invite: closes it and adds the user to the grant's vault with the invite's role.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when the invite was closed or expired meanwhile, the account that
    /// sent it was disabled meanwhile, or it does not belong
    /// to the grant's vault; [`StoreError::AlreadyMember`]; [`StoreError::HandleTaken`] for a
    /// wanted handle in use; [`StoreError::QuotaExceeded`] when the vault has `max_members`
    /// members already (R-3.8.21: the quota was lowered after the invite); database failures.
    pub async fn accept_invite(
        &self,
        grant: &Grant,
        invite: &Invite,
        user_id: &UserId,
        wanted_handle: Option<&Handle>,
        max_members: Option<u32>,
        now: i64,
    ) -> Result<(Vault, Member), StoreError> {
        require(grant, &Action::AcceptInvite)?;
        let vault = grant.vault_id().as_str();
        let mut tx = self.pool.begin().await?;
        if !lock_vault(&mut tx, vault, now).await? {
            return Err(StoreError::NotFound);
        }
        quotas::members_left(&mut tx, vault, max_members, false, now).await?;
        let closed = sqlx::query(
            "UPDATE invites SET accepted_at = $1, accepted_by = $2 WHERE id = $3 AND vault_id = $4 \
             AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > $1 \
             AND EXISTS (SELECT 1 FROM users u WHERE u.id = invites.created_by AND u.disabled_at IS NULL)",
        )
        .bind(now)
        .bind(user_id.as_str())
        .bind(invite.id.as_str())
        .bind(vault)
        .execute(&mut *tx)
        .await?;
        if closed.rows_affected() != 1 {
            return Err(StoreError::NotFound);
        }
        let handle = pick_handle(
            &mut tx,
            vault,
            wanted_handle,
            &Handle::from_email(&invite.email),
        )
        .await?;
        let inserted = sqlx::query(
            "INSERT INTO memberships (vault_id, user_id, role, handle, created_at) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(vault)
        .bind(user_id.as_str())
        .bind(invite.role.as_str())
        .bind(handle.as_str())
        .bind(now)
        .execute(&mut *tx)
        .await;
        match inserted {
            Ok(_) => {}
            Err(e) if is_unique_violation(&e) => return Err(StoreError::AlreadyMember),
            Err(e) => return Err(e.into()),
        }
        let (id, name, owner, created): (String, String, String, i64) =
            sqlx::query_as("SELECT id, name, owner_id, created_at FROM vaults WHERE id = $1")
                .bind(vault)
                .fetch_one(&mut *tx)
                .await?;
        tx.commit().await?;
        let member = Member {
            user_id: user_id.clone(),
            email: invite.email.clone(),
            handle,
            role: invite.role,
            joined_at: now,
        };
        Ok((vault_from_row(&id, name, &owner, created)?, member))
    }
}
