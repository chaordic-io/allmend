// SPDX-License-Identifier: AGPL-3.0-or-later
//! Memberships: members, roles and handles (R-2.3, R-2.8, R-3.8.9).

use sqlx::{Any, Transaction};

use super::vaults::role_from_str;
use super::{Db, DbError, StoreError, lock_and_recheck, require};
use crate::authz::{Action, Grant, Role};
use crate::email::Email;
use crate::handle::Handle;
use crate::ids::UserId;

/// A member of a vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The member's account.
    pub user_id: UserId,
    /// The account's email.
    pub email: Email,
    /// The vault-local handle.
    pub handle: Handle,
    /// The member's role.
    pub role: Role,
    /// When they joined.
    pub joined_at: i64,
}

type MemberRow = (String, String, String, String, i64);

fn member_from_row(
    (user_id, email, handle, role, joined_at): MemberRow,
) -> Result<Member, DbError> {
    Ok(Member {
        user_id: UserId::parse(&user_id).ok_or(DbError::Corrupt("user id"))?,
        email: Email::parse(&email).map_err(|_| DbError::Corrupt("email"))?,
        handle: Handle::parse(&handle).ok_or(DbError::Corrupt("handle"))?,
        role: role_from_str(&role)?,
        joined_at,
    })
}

/// The member columns, as a literal so the queries stay static SQL.
macro_rules! member_select {
    () => {
        "SELECT m.user_id, u.email, m.handle, m.role, m.created_at FROM memberships m JOIN users u ON u.id = m.user_id"
    };
}

impl Db {
    /// The members of the grant's vault, by handle.
    ///
    /// # Errors
    /// Database failures.
    pub async fn list_members(&self, grant: &Grant) -> Result<Vec<Member>, DbError> {
        require(grant, &Action::Read)?;
        let rows: Vec<MemberRow> = sqlx::query_as(concat!(
            member_select!(),
            " WHERE m.vault_id = $1 ORDER BY m.handle"
        ))
        .bind(grant.vault_id().as_str())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(member_from_row).collect()
    }

    /// Whether every one of `users` is a member of the grant's vault, in any role: a live
    /// session's co-authors on a push (R-3.6.177). `true` for none.
    ///
    /// # Errors
    /// Database failures.
    pub async fn all_members(&self, grant: &Grant, users: &[UserId]) -> Result<bool, DbError> {
        require(grant, &Action::Write)?;
        let distinct: std::collections::BTreeSet<&str> = users.iter().map(UserId::as_str).collect();
        if distinct.is_empty() {
            return Ok(true);
        }
        // One query for the whole list (at most MAX_COAUTHORS), on every driver: `$2, $3, …`.
        let placeholders = (2..distinct.len() + 2)
            .map(|i| format!("${i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT COUNT(DISTINCT user_id) FROM memberships WHERE vault_id = $1 AND user_id IN ({placeholders})"
        );
        // Safe: the text is fixed but for the numbered placeholders; every value is bound.
        let mut query =
            sqlx::query_as::<_, (i64,)>(sqlx::AssertSqlSafe(sql)).bind(grant.vault_id().as_str());
        for user in &distinct {
            query = query.bind(*user);
        }
        let (found,) = query.fetch_one(&self.pool).await?;
        Ok(usize::try_from(found).is_ok_and(|found| found == distinct.len()))
    }

    /// Changes a member's role. The last owner cannot be demoted (R-2.8), nor the vault's account
    /// owner (R-3.8.15). An owner who is demoted loses their open invites in the same
    /// transaction (R-3.8.8).
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if the user is not a member of the grant's vault;
    /// [`StoreError::LastOwner`]; [`StoreError::AccountOwner`]; database failures.
    pub async fn change_role(
        &self,
        grant: &Grant,
        user_id: &UserId,
        role: Role,
        now: i64,
    ) -> Result<Member, StoreError> {
        require(grant, &Action::ChangeRole)?;
        let mut tx = self.pool.begin().await?;
        let current = locked_member_role(&mut tx, grant, user_id, now).await?;
        if current == Role::Owner && role != Role::Owner {
            ensure_another_owner(&mut tx, grant).await?;
            ensure_not_account_owner(&mut tx, grant, user_id).await?;
            revoke_open_invites_of(&mut tx, grant, user_id, now).await?;
        }
        sqlx::query("UPDATE memberships SET role = $1 WHERE vault_id = $2 AND user_id = $3")
            .bind(role.as_str())
            .bind(grant.vault_id().as_str())
            .bind(user_id.as_str())
            .execute(&mut *tx)
            .await?;
        let row: MemberRow = sqlx::query_as(concat!(
            member_select!(),
            " WHERE m.vault_id = $1 AND m.user_id = $2"
        ))
        .bind(grant.vault_id().as_str())
        .bind(user_id.as_str())
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(member_from_row(row)?)
    }

    /// Removes a member. The last owner cannot be removed (R-2.8), nor the vault's account owner
    /// (R-3.8.15). A removed owner's open invites are revoked in the same transaction (R-3.8.8).
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if the user is not a member of the grant's vault;
    /// [`StoreError::LastOwner`]; [`StoreError::AccountOwner`]; database failures.
    pub async fn remove_member(
        &self,
        grant: &Grant,
        user_id: &UserId,
        now: i64,
    ) -> Result<(), StoreError> {
        require(grant, &Action::RemoveMember)?;
        let mut tx = self.pool.begin().await?;
        if locked_member_role(&mut tx, grant, user_id, now).await? == Role::Owner {
            ensure_another_owner(&mut tx, grant).await?;
            ensure_not_account_owner(&mut tx, grant, user_id).await?;
            revoke_open_invites_of(&mut tx, grant, user_id, now).await?;
        }
        sqlx::query("DELETE FROM memberships WHERE vault_id = $1 AND user_id = $2")
            .bind(grant.vault_id().as_str())
            .bind(user_id.as_str())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}

/// Locks the grant's vault and returns the member's current role.
async fn locked_member_role(
    tx: &mut Transaction<'_, Any>,
    grant: &Grant,
    user_id: &UserId,
    now: i64,
) -> Result<Role, StoreError> {
    lock_and_recheck(tx, grant, now).await?;
    let role: Option<(String,)> =
        sqlx::query_as("SELECT role FROM memberships WHERE vault_id = $1 AND user_id = $2")
            .bind(grant.vault_id().as_str())
            .bind(user_id.as_str())
            .fetch_optional(&mut **tx)
            .await?;
    let (role,) = role.ok_or(StoreError::NotFound)?;
    Ok(role_from_str(&role)?)
}

async fn ensure_another_owner(
    tx: &mut Transaction<'_, Any>,
    grant: &Grant,
) -> Result<(), StoreError> {
    let (owners,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM memberships WHERE vault_id = $1 AND role = 'owner'")
            .bind(grant.vault_id().as_str())
            .fetch_one(&mut **tx)
            .await?;
    if owners > 1 {
        Ok(())
    } else {
        Err(StoreError::LastOwner)
    }
}

/// Refuses when the user is the vault's account owner (`vaults.owner_id`), who stays an owner
/// until the vault is transferred (R-3.8.15).
async fn ensure_not_account_owner(
    tx: &mut Transaction<'_, Any>,
    grant: &Grant,
    user_id: &UserId,
) -> Result<(), StoreError> {
    let (owner,): (String,) = sqlx::query_as("SELECT owner_id FROM vaults WHERE id = $1")
        .bind(grant.vault_id().as_str())
        .fetch_one(&mut **tx)
        .await?;
    if owner == user_id.as_str() {
        Err(StoreError::AccountOwner)
    } else {
        Ok(())
    }
}

/// Revokes the open invites the user made in the grant's vault: an invite never outlives its
/// creator's right to make it (R-2.6, R-3.8.8).
async fn revoke_open_invites_of(
    tx: &mut Transaction<'_, Any>,
    grant: &Grant,
    user_id: &UserId,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE invites SET revoked_at = $1 WHERE vault_id = $2 AND created_by = $3 \
         AND accepted_at IS NULL AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(grant.vault_id().as_str())
    .bind(user_id.as_str())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The handle to give a new member: `wanted` if given (refused when taken), otherwise `default`
/// made unique with a numeric suffix.
pub(super) async fn pick_handle(
    tx: &mut Transaction<'_, Any>,
    vault_id: &str,
    wanted: Option<&Handle>,
    default: &Handle,
) -> Result<Handle, StoreError> {
    if let Some(wanted) = wanted {
        return if handle_taken(tx, vault_id, wanted).await? {
            Err(StoreError::HandleTaken)
        } else {
            Ok(wanted.clone())
        };
    }
    if !handle_taken(tx, vault_id, default).await? {
        return Ok(default.clone());
    }
    for n in 2..1000 {
        let candidate = default.with_suffix(n);
        if !handle_taken(tx, vault_id, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(StoreError::HandleTaken)
}

async fn handle_taken(
    tx: &mut Transaction<'_, Any>,
    vault_id: &str,
    handle: &Handle,
) -> Result<bool, sqlx::Error> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT user_id FROM memberships WHERE vault_id = $1 AND handle = $2")
            .bind(vault_id)
            .bind(handle.as_str())
            .fetch_optional(&mut **tx)
            .await?;
    Ok(row.is_some())
}
