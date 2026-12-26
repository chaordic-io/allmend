// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync client (`docs/spec/04-sync.md` "Protocol", `docs/SPEC.md` 3.4.1) and the sync wire
//! types it shares with the vault store and `allmend-server` ([`wire`]).
//!
//! [`SyncClient`] runs one round at a time over a [`SyncTransport`]: [`MemoryServer`] in
//! process, [`HttpTransport`] (feature `http`) to `allmend-server`. [`SyncRunner`] (native) keeps a
//! client going: it follows the server's event stream, pushes local edits after a short
//! debounce and retries with backoff while offline.

#[cfg(not(target_arch = "wasm32"))]
pub mod account;
mod attribution;
mod client;
mod confirm;
#[cfg(not(target_arch = "wasm32"))]
mod exec;
#[cfg(all(feature = "http", not(target_arch = "wasm32")))]
mod http;
mod naming;
mod remote;
#[cfg(not(target_arch = "wasm32"))]
mod runner;
mod sse;
mod state;
mod transport;
pub mod wire;

pub use attribution::{ActorRefusal, CoauthorRefusal, pushed_actor, pushed_coauthors};
pub use client::{
    LinkError, LocalChanges, MAX_OPS_PER_PUSH, MergedFile, RoundFailure, SyncClient, SyncError,
    SyncOptions, SyncReport, SyncStatus, WaitingCount, is_synced, waiting_changes,
};
pub use confirm::{ConfirmError, is_offline};
#[cfg(not(target_arch = "wasm32"))]
pub use exec::block_on;
#[cfg(all(feature = "http", not(target_arch = "wasm32")))]
pub use http::{EVENT_SILENCE, HttpTransport, new_trace_id, traceparent};
pub use naming::{name_as_listed, name_vault};
pub use remote::{Remote, RemoteError, disconnect};
#[cfg(not(target_arch = "wasm32"))]
pub use runner::{RunnerOptions, SyncRunner};
pub use sse::{SseEvent, SseLine, SseReader};
pub use state::{
    BASE_BLOBS_DIR, MemberRole, PendingPush, STATE_PATH, SYNC_DIR, StateError, SyncState,
    base_blob_path,
};
pub use transport::{
    AsyncTransport, Blocking, ChangesPage, EventStream, ListedMember, MaybeSendSync, MembersAnswer,
    MemoryServer, MemoryTransport, PushOutcome, QUOTA_EXCEEDED, ServerEvent, SyncTransport,
    TransportError, TransportFuture,
};

#[cfg(test)]
mod tests;
