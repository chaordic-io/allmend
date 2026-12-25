// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vaults (R-2.5, R-3.8.12).

use super::{Db, DbError, StoreError, lock_and_recheck, quotas, require};
use crate::authz::{Action, Grant, Role};
use crate::config::HostedConfig;
use crate::handle::Handle;
use crate::ids::{UserId, VaultId};
use sqlx::{Any, Transaction};

/// A vault's account record (its content lives in the vault store).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vault {
    /// The vault's id.
    pub id: VaultId,
    /// Its display name.
    pub name: String,
    /// The account it belongs to (its creator, until a transfer, R-3.8.15).
    pub owner_id: UserId,
    /// When it was created.
    pub created_at: i64,
}

/// A deleted vault's account record, kept until its purge (R-3.8.12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletedVault {
    /// The vault as it was.
    pub vault: Vault,
    /// When it was deleted (unix seconds).
    pub deleted_at: i64,
    /// Whether the purge of its data has begun (it can no longer be restored).
    pub purge_started: bool,
}

/// A vault and the caller's role in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultWithRole {
    /// The vault.
    pub vault: Vault,
    /// The caller's role.
    pub role: Role,
}

pub(super) fn vault_from_row(
    id: &str,
    name: String,
    owner: &str,
    created_at: i64,
) -> Result<Vault, DbError> {
    Ok(Vault {
        id: VaultId::parse(id).ok_or(DbError::Corrupt("vault id"))?,
        name,
        owner_id: UserId::parse(owner).ok_or(DbError::Corrupt("user id"))?,
        created_at,
    })
}

pub(super) fn role_from_str(s: &str) -> Result<Role, DbError> {
    Role::parse(s).ok_or(DbError::Corrupt("role"))
}

impl Db {
    /// Creates the account record of a vault (already created in the store, R-3.9.1) with its
    /// creator as its first owner, unless the creator owns `max_vaults` vaults already
    /// (R-3.8.21; none: no limit).
    ///
    /// # Errors
    /// [`StoreError::QuotaExceeded`]; database failures.
    pub async fn create_vault(
        &self,
        id: &VaultId,
        owner: &UserId,
        name: &str,
        handle: &Handle,
        max_vaults: Option<u32>,
        now: i64,
    ) -> Result<Vault, StoreError> {
        let mut tx = self.pool.begin().await?;
        let vault = insert_vault(&mut tx, id, owner, name, handle, max_vaults, now).await?;
        tx.commit().await?;
        Ok(vault)
    }

    /// Every vault that is not deleted (for system jobs such as GC, never for a request).
    ///
    /// # Errors
    /// Database failures.
    pub async fn all_vault_ids(&self) -> Result<Vec<VaultId>, DbError> {
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT id FROM vaults WHERE deleted_at IS NULL ORDER BY id")
                .fetch_all(&self.pool)
                .await?;
        rows.iter()
            .map(|(id,)| VaultId::parse(id).ok_or(DbError::Corrupt("vault id")))
            .collect()
    }

    /// A vault's name, deleted or not (for the operator's command line, never for a request).
    ///
    /// # Errors
    /// Database failures.
    pub async fn vault_name(&self, id: &VaultId) -> Result<Option<String>, DbError> {
        let row: Option<(String,)> = sqlx::query_as("SELECT name FROM vaults WHERE id = $1")
            .bind(id.as_str())
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|(name,)| name))
    }

    /// The vaults the user is a member of, with their role, by name.
    ///
    /// # Errors
    /// Database failures.
    pub async fn list_vaults(&self, user_id: &UserId) -> Result<Vec<VaultWithRole>, DbError> {
        let rows: Vec<(String, String, String, i64, String)> = sqlx::query_as(
            "SELECT v.id, v.name, v.owner_id, v.created_at, m.role \
             FROM memberships m JOIN vaults v ON v.id = m.vault_id \
             WHERE m.user_id = $1 AND v.deleted_at IS NULL ORDER BY v.name, v.id",
        )
        .bind(user_id.as_str())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(id, name, owner, created, role)| {
                Ok(VaultWithRole {
                    vault: vault_from_row(&id, name, &owner, created)?,
                    role: role_from_str(&role)?,
                })
            })
            .collect()
    }

    /// The user's role in the vault (the input to `authz`); `None` when they are not a member or
    /// the vault does not exist or was deleted.
    ///
    /// # Errors
    /// Database failures.
    pub async fn vault_role(
        &self,
        user_id: &UserId,
        vault_id: &VaultId,
    ) -> Result<Option<Role>, DbError> {
        let role: Option<(String,)> = sqlx::query_as(
            "SELECT m.role FROM memberships m JOIN vaults v ON v.id = m.vault_id \
             WHERE m.user_id = $1 AND m.vault_id = $2 AND v.deleted_at IS NULL",
        )
        .bind(user_id.as_str())
        .bind(vault_id.as_str())
        .fetch_optional(&self.pool)
        .await?;
        role.map(|(r,)| role_from_str(&r)).transpose()
    }

    /// The vault the grant is for.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if it was deleted meanwhile; database failures.
    pub async fn vault(&self, grant: &Grant) -> Result<Vault, StoreError> {
        require(grant, &Action::Read)?;
        let row: Option<(String, String, String, i64)> = sqlx::query_as(
            "SELECT id, name, owner_id, created_at FROM vaults WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(grant.vault_id().as_str())
        .fetch_optional(&self.pool)
        .await?;
        let (id, name, owner, created) = row.ok_or(StoreError::NotFound)?;
        Ok(vault_from_row(&id, name, &owner, created)?)
    }

    /// Renames the vault the grant is for.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if it was deleted meanwhile; database failures.
    pub async fn rename_vault(
        &self,
        grant: &Grant,
        name: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        require(grant, &Action::Rename)?;
        let mut tx = self.pool.begin().await?;
        lock_and_recheck(&mut tx, grant, now).await?;
        sqlx::query("UPDATE vaults SET name = $1 WHERE id = $2")
            .bind(name)
            .bind(grant.vault_id().as_str())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Transfers the vault's account (`owner_id`: tenancy and quotas) to another owner of it
    /// (R-3.8.15). Only the current account owner may (assumed 2026-11-27, not confirmed);
    /// transferring to oneself changes nothing.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if the vault was deleted or `to` is not a member;
    /// [`StoreError::NotAnOwner`] if `to` is a member but not an owner;
    /// [`StoreError::Denied`] when the caller is not the account owner;
    /// [`StoreError::QuotaExceeded`] when `to` owns `quotas.vaults_per_account` vaults already,
    /// or the vault's bytes would take `to` past `quotas.storage_per_account` (R-3.8.21);
    /// database failures.
    pub async fn transfer_vault(
        &self,
        grant: &Grant,
        to: &UserId,
        quotas: HostedConfig,
        now: i64,
    ) -> Result<Vault, StoreError> {
        require(grant, &Action::ChangeRole)?;
        let mut tx = self.pool.begin().await?;
        lock_and_recheck(&mut tx, grant, now).await?;
        let (id, name, owner, created): (String, String, String, i64) = sqlx::query_as(
            "SELECT id, name, owner_id, created_at FROM vaults WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(grant.vault_id().as_str())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        if grant.user().map(UserId::as_str) != Some(owner.as_str()) {
            return Err(StoreError::Denied(crate::authz::Denied::Forbidden));
        }
        let role: Option<(String,)> =
            sqlx::query_as("SELECT role FROM memberships WHERE vault_id = $1 AND user_id = $2")
                .bind(grant.vault_id().as_str())
                .bind(to.as_str())
                .fetch_optional(&mut *tx)
                .await?;
        let (role,) = role.ok_or(StoreError::NotFound)?;
        if role_from_str(&role)? != Role::Owner {
            return Err(StoreError::NotAnOwner);
        }
        // To oneself changes nothing, so it counts nothing.
        if to.as_str() != owner {
            quotas::vaults_left(&mut tx, to, quotas.vaults_per_account).await?;
            let vault = grant.vault_id().as_str();
            quotas::storage_left_for(&mut tx, to, quotas.storage_per_account, vault).await?;
        }
        sqlx::query("UPDATE vaults SET owner_id = $1 WHERE id = $2")
            .bind(to.as_str())
            .bind(grant.vault_id().as_str())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        let mut vault = vault_from_row(&id, name, &owner, created)?;
        vault.owner_id = to.clone();
        Ok(vault)
    }

    /// Deletes the vault the grant is for: from then on it is gone for every member and token at
    /// once. The row is kept (soft delete) until the vault store's data is purged.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if it was deleted already; database failures.
    pub async fn delete_vault(&self, grant: &Grant, now: i64) -> Result<(), StoreError> {
        require(grant, &Action::Delete)?;
        let mut tx = self.pool.begin().await?;
        lock_and_recheck(&mut tx, grant, now).await?;
        sqlx::query("UPDATE vaults SET deleted_at = $1 WHERE id = $2")
            .bind(now)
            .bind(grant.vault_id().as_str())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// A deleted vault's record, for deciding on a restore ([`crate::authz::authorize_restore`]);
    /// `None` when there is no such vault or it is not deleted. No grant: a deleted vault has
    /// none, and the decision comes after.
    ///
    /// # Errors
    /// Database failures.
    pub async fn deleted_vault(&self, vault_id: &VaultId) -> Result<Option<DeletedVault>, DbError> {
        let row: Option<(String, String, String, i64, i64, Option<i64>)> = sqlx::query_as(
            "SELECT id, name, owner_id, created_at, deleted_at, purge_started_at FROM vaults \
             WHERE id = $1 AND deleted_at IS NOT NULL",
        )
        .bind(vault_id.as_str())
        .fetch_optional(&self.pool)
        .await?;
        row.map(|(id, name, owner, created, deleted_at, purge)| {
            Ok(DeletedVault {
                vault: vault_from_row(&id, name, &owner, created)?,
                deleted_at,
                purge_started: purge.is_some(),
            })
        })
        .transpose()
    }

    /// Restores the deleted vault the grant is for (R-3.8.12): its members are back with their
    /// roles. Its invites stay revoked and it stays out of its agent tokens' scopes (assumed
    /// 2026-11-28, not confirmed), so no credential handed out before the deletion works again.
    /// The update itself checks again that the caller is the account owner, that the vault is
    /// still deleted, inside the `keep_secs` after its deletion and not being purged, so it never
    /// races a purge.
    ///
    /// A restored vault counts towards its account owner's vaults and storage again
    /// (`quotas`, R-3.8.21).
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when the vault may no longer be restored;
    /// [`StoreError::QuotaExceeded`]; database failures.
    pub async fn restore_vault(
        &self,
        grant: &Grant,
        keep_secs: i64,
        quotas: HostedConfig,
        now: i64,
    ) -> Result<Vault, StoreError> {
        require(grant, &Action::Restore)?;
        let user = grant.user().ok_or(StoreError::NotFound)?;
        let vault_id = grant.vault_id().as_str();
        let mut tx = self.pool.begin().await?;
        quotas::vaults_left(&mut tx, user, quotas.vaults_per_account).await?;
        quotas::storage_left_for(&mut tx, user, quotas.storage_per_account, vault_id).await?;
        let restored = sqlx::query(
            "UPDATE vaults SET deleted_at = NULL, updated_at = $1 WHERE id = $2 AND owner_id = $3 \
             AND deleted_at IS NOT NULL AND deleted_at > $4 AND purge_started_at IS NULL",
        )
        .bind(now)
        .bind(vault_id)
        .bind(user.as_str())
        .bind(now.saturating_sub(keep_secs))
        .execute(&mut *tx)
        .await?;
        if restored.rows_affected() != 1 {
            return Err(StoreError::NotFound);
        }
        sqlx::query(
            "UPDATE invites SET revoked_at = $1 \
             WHERE vault_id = $2 AND accepted_at IS NULL AND revoked_at IS NULL",
        )
        .bind(now)
        .bind(vault_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM agent_token_vaults WHERE vault_id = $1")
            .bind(vault_id)
            .execute(&mut *tx)
            .await?;
        let (id, name, owner, created): (String, String, String, i64) =
            sqlx::query_as("SELECT id, name, owner_id, created_at FROM vaults WHERE id = $1")
                .bind(vault_id)
                .fetch_one(&mut *tx)
                .await?;
        tx.commit().await?;
        Ok(vault_from_row(&id, name, &owner, created)?)
    }

    /// The deleted vaults whose purge is due: deleted at or before `cutoff`, or with their purge
    /// begun (a failed one, or a removed account's, R-3.8.23) (for the purge job, never for a
    /// request; R-3.8.12).
    ///
    /// # Errors
    /// Database failures.
    pub async fn vaults_due_for_purge(&self, cutoff: i64) -> Result<Vec<VaultId>, DbError> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT id FROM vaults WHERE deleted_at IS NOT NULL \
             AND (deleted_at <= $1 OR purge_started_at IS NOT NULL) ORDER BY id",
        )
        .bind(cutoff)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|(id,)| VaultId::parse(id).ok_or(DbError::Corrupt("vault id")))
            .collect()
    }

    /// Marks the purge of a deleted vault as begun, if it is still deleted and was deleted at
    /// or before `cutoff` (or its purge was begun already); from then on it can no longer be
    /// restored. Returns whether the purge
    /// may go ahead (a vault restored meanwhile is left alone).
    ///
    /// # Errors
    /// Database failures.
    pub async fn begin_vault_purge(
        &self,
        vault_id: &VaultId,
        cutoff: i64,
        now: i64,
    ) -> Result<bool, DbError> {
        let done = sqlx::query(
            "UPDATE vaults SET purge_started_at = COALESCE(purge_started_at, $1) \
             WHERE id = $2 AND deleted_at IS NOT NULL \
             AND (deleted_at <= $3 OR purge_started_at IS NOT NULL)",
        )
        .bind(now)
        .bind(vault_id.as_str())
        .bind(cutoff)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Deletes a purged vault's account record and every row of it (memberships, invites, its
    /// place in agent tokens' scopes, its stored blobs' sizes), once its store data is gone. Only a vault whose purge has
    /// begun ([`Db::begin_vault_purge`]) is deleted.
    ///
    /// # Errors
    /// Database failures.
    pub async fn finish_vault_purge(&self, vault_id: &VaultId) -> Result<(), DbError> {
        let mut tx = self.pool.begin().await?;
        let purging: Option<(String,)> =
            sqlx::query_as("SELECT id FROM vaults WHERE id = $1 AND purge_started_at IS NOT NULL")
                .bind(vault_id.as_str())
                .fetch_optional(&mut *tx)
                .await?;
        if purging.is_none() {
            return Ok(());
        }
        // The rows that refer to it go first, also where the database does not cascade.
        for delete in [
            "DELETE FROM agent_token_vaults WHERE vault_id = $1",
            "DELETE FROM invites WHERE vault_id = $1",
            "DELETE FROM memberships WHERE vault_id = $1",
            "DELETE FROM vault_blobs WHERE vault_id = $1",
            "DELETE FROM storage_uncounted WHERE vault_id = $1",
            "DELETE FROM vaults WHERE id = $1",
        ] {
            sqlx::query(delete)
                .bind(vault_id.as_str())
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

/// Inserts a vault's account record and its creator's ownership in `tx`, unless the creator owns
/// `max_vaults` vaults already ([`Db::create_vault`]).
pub(super) async fn insert_vault(
    tx: &mut Transaction<'_, Any>,
    id: &VaultId,
    owner: &UserId,
    name: &str,
    handle: &Handle,
    max_vaults: Option<u32>,
    now: i64,
) -> Result<Vault, StoreError> {
    quotas::vaults_left(tx, owner, max_vaults).await?;
    sqlx::query(
        "INSERT INTO vaults (id, name, owner_id, created_at, updated_at) VALUES ($1, $2, $3, $4, $4)",
    )
    .bind(id.as_str())
    .bind(name)
    .bind(owner.as_str())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO memberships (vault_id, user_id, role, handle, created_at) VALUES ($1, $2, 'owner', $3, $4)",
    )
    .bind(id.as_str())
    .bind(owner.as_str())
    .bind(handle.as_str())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(Vault {
        id: id.clone(),
        name: name.to_owned(),
        owner_id: owner.clone(),
        created_at: now,
    })
}
