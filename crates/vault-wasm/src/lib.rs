// SPDX-License-Identifier: AGPL-3.0-or-later
//! `vault-core` for the web client: WASM with JavaScript bindings (`docs/proposals/sync-server.md`
//! step 6, `docs/SPEC.md` 3.12). The vault itself is `vault_core::session`, the same as on every
//! other client; this crate adds what only the browser needs:
//!
//! - [`mirror`]: the storage bridge, an in-memory mirror of the vault journaled and flushed
//!   through JavaScript (a picked folder or OPFS);
//! - `bindings` (wasm32 only): the `wasm-bindgen` exports over the session;
//! - [`sync`]: the web app's sync with the server that serves it (R-3.12.8 to R-3.12.12): the
//!   transport over `fetch`, the event stream, Open from server and confirmed claims;
//! - [`zone`]: the browser's time zone from what it reports.

pub mod mirror;
pub mod sync;
pub mod zone;

#[cfg(target_arch = "wasm32")]
mod bindings;

#[cfg(test)]
mod tests;
