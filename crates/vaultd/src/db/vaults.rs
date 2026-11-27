//! Vaults (R-2.5, R-3.8.12).

use super::{Db, DbError, StoreError, lock_and_recheck, require};
use crate::authz::{Action, Grant, Role};
use crate::handle::Handle;
use crate::ids::{UserId, VaultId};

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
    /// creator as its first owner.
    ///
    /// # Errors
    /// Database failures.
    pub async fn create_vault(
        &self,
        id: &VaultId,
        owner: &UserId,
        name: &str,
        handle: &Handle,
        now: i64,
    ) -> Result<Vault, DbError> {
        let id = id.clone();
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO vaults (id, name, owner_id, created_at, updated_at) VALUES ($1, $2, $3, $4, $4)")
            .bind(id.as_str())
            .bind(name)
            .bind(owner.as_str())
            .bind(now)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO memberships (vault_id, user_id, role, handle, created_at) VALUES ($1, $2, 'owner', $3, $4)",
        )
        .bind(id.as_str())
        .bind(owner.as_str())
        .bind(handle.as_str())
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Vault {
            id,
            name: name.to_owned(),
            owner_id: owner.clone(),
            created_at: now,
        })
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

    /// Transfers the vault's account (`owner_id`: quotas and billing) to another owner of it
    /// (R-3.8.15). Only the current account owner may (assumed 2026-11-27, not confirmed);
    /// transferring to oneself changes nothing.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if the vault was deleted or `to` is not a member;
    /// [`StoreError::NotAnOwner`] if `to` is a member but not an owner;
    /// [`StoreError::Denied`] when the caller is not the account owner; database failures.
    pub async fn transfer_vault(
        &self,
        grant: &Grant,
        to: &UserId,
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
}
