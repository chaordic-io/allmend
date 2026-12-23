// SPDX-License-Identifier: AGPL-3.0-or-later
//! Live co-editing's requests (docs/SPEC.md R-3.9.15, R-3.9.16; docs/proposals/app-sync.md
//! §3.15): an app's presence, and a live session's messages to the note's other participants.
//! What members hear of them comes on the vault's live event stream (`GET
//! /vaults/{id}/events?live=`, [`super::sync::events`]). Only people take part: agents keep
//! writing files, so an agent token is refused (403 `user_token_required`).

use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;

use super::extract::{Json, SyncCaller};
use super::{ApiError, AppState};
use crate::authz::Action;
use crate::live::{self, LiveError};
use crate::sync::{LiveFailure, Relayed};

/// The caller as a person (`user:<id>`), or the refusal for an agent token: presence, the relay
/// and the live event stream ([`super::sync::events`]) take part only as a person.
pub(super) fn person(caller: &SyncCaller) -> Result<String, ApiError> {
    if caller.actor.kind() == vault_store::ActorKind::User && caller.device.is_some() {
        Ok(caller.actor.to_string())
    } else {
        Err(ApiError::UserTokenRequired)
    }
}

/// Checks a participant id, refused on `field` (`participant` in a request's body, `live` in the
/// live event stream's query).
pub(super) fn participant_in(field: &'static str, id: &str) -> Result<(), ApiError> {
    if live::valid_participant(id) {
        Ok(())
    } else {
        Err(ApiError::Validation {
            field,
            detail: "16 to 64 of A-Z, a-z, 0-9, '_' and '-'",
        })
    }
}

fn participant(id: &str) -> Result<(), ApiError> {
    participant_in("participant", id)
}

fn note(path: &str) -> Result<(), ApiError> {
    if live::valid_note(path) {
        Ok(())
    } else {
        Err(ApiError::Validation {
            field: "note",
            detail: "a note's path: 1 to 1024 bytes without control characters",
        })
    }
}

fn refused(e: LiveFailure) -> ApiError {
    match e {
        LiveFailure::Refused(LiveError::NotYours) => ApiError::Validation {
            field: "participant",
            detail: "another person's participant",
        },
        LiveFailure::Refused(LiveError::Full) => ApiError::Validation {
            field: "participant",
            detail: "the vault has as many participants as it takes",
        },
        LiveFailure::Refused(LiveError::NotOpen) => ApiError::Validation {
            field: "note",
            detail: "the participant does not have this note open as an editor",
        },
        LiveFailure::WrongGrant(e) => ApiError::Internal(e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PresenceRequest {
    participant: String,
    /// The note open; `null` or missing when the participant has none open any more.
    #[serde(default)]
    note: Option<String>,
}

/// `POST /vaults/{vault_id}/presence` `{participant, note?}` → 204 (viewer+, a person): the note
/// the participant has open, repeated every 15 s (R-3.9.15).
pub(super) async fn presence(
    State(state): State<AppState>,
    caller: SyncCaller,
    Json(body): Json<PresenceRequest>,
) -> Result<StatusCode, ApiError> {
    let actor = person(&caller)?;
    let grant = caller.authorize(Action::Read)?;
    participant(&body.participant)?;
    if let Some(path) = &body.note {
        note(path)?;
    }
    let editor = caller.authorize(Action::Write).is_ok();
    let request = live::Announce {
        participant: body.participant,
        actor,
        note: body.note,
        editor,
    };
    state
        .sync()
        .announce_presence(&grant, request)
        .await
        .map_err(refused)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RelayRequest {
    participant: String,
    note: String,
    /// The message, base64, passed on unread.
    data: String,
}

/// `POST /vaults/{vault_id}/relay` `{participant, note, data}` → 204 (editor+, a person, with the
/// note open): `data` goes to the note's other participants' live streams as `relay` (R-3.9.16).
pub(super) async fn relay(
    State(state): State<AppState>,
    caller: SyncCaller,
    Json(body): Json<RelayRequest>,
) -> Result<StatusCode, ApiError> {
    let actor = person(&caller)?;
    let grant = caller.authorize(Action::Write)?;
    participant(&body.participant)?;
    note(&body.note)?;
    if !live::valid_data(&body.data) {
        return Err(ApiError::Validation {
            field: "data",
            detail: "base64",
        });
    }
    let relayed = Relayed {
        note: body.note,
        from: body.participant,
        data: body.data,
    };
    state
        .sync()
        .relay_message(&grant, &actor, relayed)
        .await
        .map_err(refused)?;
    Ok(StatusCode::NO_CONTENT)
}
