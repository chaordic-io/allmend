// SPDX-License-Identifier: AGPL-3.0-or-later
//! A vault's invites, as its owner makes and withdraws them (R-3.8.8, R-3.8.22): the desktop
//! app's Settings → People asks these (docs/proposals/open-vaults-and-unknown-projects.md, task
//! 06), the web app the same endpoints from the page. The server keeps the invites; nothing of
//! them is written anywhere on this computer.

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::api::{AccountApi, ApiFailure};
use super::hosting::path_segment;

/// An open invite as `GET /vaults/{id}/invites` lists it (R-3.8.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct VaultInvite {
    /// The invite's id on the server.
    pub id: String,
    /// The address invited.
    pub email: String,
    /// `editor` or `viewer`.
    pub role: String,
    /// RFC 3339.
    pub created_at: String,
    /// RFC 3339.
    pub expires_at: String,
}

/// A vault's invites as its Settings shows them: whether this account owns the vault (the role
/// the server gives it), and, for an owner, the open invites, newest first. Nobody else is
/// shown invites, or asked for them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultInvites {
    /// This account is an owner of the vault.
    pub owner: bool,
    /// The open invites; empty unless `owner`.
    pub invites: Vec<VaultInvite>,
}

/// An invite just made: the invite, and the link that carries its token (R-3.8.22), shown once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedInvite {
    /// The invite.
    pub invite: VaultInvite,
    /// The invite link: the server's URL with the token in its fragment.
    pub link: String,
}

#[derive(Deserialize)]
struct Listed {
    invites: Vec<VaultInvite>,
}

#[derive(Deserialize)]
struct Created {
    invite: VaultInvite,
    link: String,
}

fn decoded<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T, ApiFailure> {
    serde_json::from_value(v).map_err(|e| ApiFailure::Protocol(e.to_string()))
}

/// The roles an invite may give (R-3.8.8): owners are made by a role change.
fn invite_role(role: &str) -> Result<(), ApiFailure> {
    if role == "editor" || role == "viewer" {
        return Ok(());
    }
    Err(ApiFailure::Refused {
        status: 422,
        code: "validation_failed".to_owned(),
        message: "invites are for editors or viewers".to_owned(),
        field: Some("role".to_owned()),
        paths: Vec::new(),
    })
}

impl AccountApi {
    /// `GET /vaults/{vault_id}` for the account's role, then, for an owner,
    /// `GET /vaults/{vault_id}/invites` (R-3.8.8): the vault's open, unexpired invites.
    ///
    /// # Errors
    /// As [`super::send_json`]; [`ApiFailure::Protocol`] for an answer that is not understood.
    pub fn vault_invites(&self, token: &str, vault_id: &str) -> Result<VaultInvites, ApiFailure> {
        path_segment(vault_id, "vault")?;
        let vault = self.send(
            Method::GET,
            &format!("/vaults/{vault_id}"),
            Some(token),
            None,
        )?;
        let role = vault["vault"]["role"]
            .as_str()
            .ok_or_else(|| ApiFailure::Protocol("the answer names no role".to_owned()))?;
        if role != "owner" {
            return Ok(VaultInvites {
                owner: false,
                invites: Vec::new(),
            });
        }
        let path = format!("/vaults/{vault_id}/invites");
        let listed: Listed = decoded(self.send(Method::GET, &path, Some(token), None)?)?;
        Ok(VaultInvites {
            owner: true,
            invites: listed.invites,
        })
    }

    /// `POST /vaults/{vault_id}/invites {email, role}` (R-3.8.8): invites `email` as `role`
    /// (`editor` or `viewer`) for the server's default validity, 7 days; the invite and its link.
    ///
    /// # Errors
    /// As [`super::send_json`]: 409 `already_member`, 409 `invite_pending` (an open invite to
    /// the address), 403 `quota_exceeded` (the vault's member quota, R-3.8.21), 403 `forbidden`
    /// (not an owner), 422 `validation_failed` (field `email`; field `role`, also refused here
    /// before anything is sent); [`ApiFailure::Protocol`] for an answer that is not understood.
    pub fn create_invite(
        &self,
        token: &str,
        vault_id: &str,
        email: &str,
        role: &str,
    ) -> Result<CreatedInvite, ApiFailure> {
        path_segment(vault_id, "vault")?;
        invite_role(role)?;
        let body = json!({ "email": email.trim(), "role": role });
        let path = format!("/vaults/{vault_id}/invites");
        let created: Created =
            decoded(self.send(Method::POST, &path, Some(token), Some(&body))?)?;
        Ok(CreatedInvite {
            invite: created.invite,
            link: created.link,
        })
    }

    /// `DELETE /vaults/{vault_id}/invites/{invite_id}` (R-3.8.8): withdraws an open invite.
    ///
    /// # Errors
    /// As [`super::send_json`]: 404 `not_found` for no such open invite, 403 `forbidden` for an
    /// account that is not an owner.
    pub fn revoke_invite(
        &self,
        token: &str,
        vault_id: &str,
        invite_id: &str,
    ) -> Result<(), ApiFailure> {
        path_segment(vault_id, "vault")?;
        path_segment(invite_id, "invite")?;
        let path = format!("/vaults/{vault_id}/invites/{invite_id}");
        self.send(Method::DELETE, &path, Some(token), None)
            .map(drop)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn api() -> AccountApi {
        // Nothing listens there: a request that got past the checks would fail as offline.
        AccountApi::new("http://127.0.0.1:9", AccountApi::default_client().unwrap())
    }

    fn refused_code(e: &ApiFailure) -> Option<(&str, Option<&str>)> {
        match e {
            ApiFailure::Refused { code, field, .. } => Some((code.as_str(), field.as_deref())),
            _ => None,
        }
    }

    /// R-3.8.8: owners are made by a role change, never by an invite; the role is refused here,
    /// before anything reaches the server.
    #[test]
    fn r_3_8_8_an_invite_is_for_an_editor_or_a_viewer_only() {
        for role in ["owner", "admin", "", "Editor"] {
            let e = api()
                .create_invite("t", "v1", "ana@example.org", role)
                .unwrap_err();
            assert_eq!(
                refused_code(&e),
                Some(("validation_failed", Some("role"))),
                "{role}"
            );
        }
    }

    /// Only an id the server could have made reaches a path (as R-3.8.24's archive requests).
    #[test]
    fn r_3_8_8_only_ids_the_server_could_make_reach_a_path() {
        for (vault, invite) in [("../x", "i1"), ("v1", "a/b"), ("", "i1"), ("v1", "")] {
            let e = api().revoke_invite("t", vault, invite).unwrap_err();
            assert_eq!(
                refused_code(&e),
                Some(("not_found", None)),
                "{vault} {invite}"
            );
        }
        let e = api().vault_invites("t", "v?x").unwrap_err();
        assert_eq!(refused_code(&e), Some(("not_found", None)));
        let e = api()
            .create_invite("t", "v 1", "ana@example.org", "editor")
            .unwrap_err();
        assert_eq!(refused_code(&e), Some(("not_found", None)));
    }

    /// The server's invite reads as the app shows it, in its field names.
    #[test]
    fn r_3_8_8_an_invite_reads_the_server_s_shape_and_serializes_for_the_app() {
        let listed: Listed = decoded(json!({ "invites": [{
            "id": "inv_1", "email": "ana@example.org", "role": "editor",
            "created_at": "2026-12-26T10:00:00Z", "expires_at": "2027-01-02T10:00:00Z"
        }]}))
        .unwrap();
        let shown = serde_json::to_value(&listed.invites[0]).unwrap();
        assert_eq!(
            shown,
            json!({ "id": "inv_1", "email": "ana@example.org", "role": "editor",
                    "createdAt": "2026-12-26T10:00:00Z", "expiresAt": "2027-01-02T10:00:00Z" })
        );
        assert!(decoded::<Listed>(json!({ "invites": [{ "id": "x" }] })).is_err());
    }
}
