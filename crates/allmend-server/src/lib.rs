// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend-server`, the sync server (`docs/spec/05-server.md`).
//!
//! This crate holds the account database (users, vaults, memberships, device and agent tokens,
//! invites; SQLite or Postgres), the account HTTP API, authorisation (`authz`, the one place where
//! access is decided) and the process around them (config, logging, graceful shutdown), the sync
//! API on top of the vault store (`vault-store`), and the remote MCP endpoint (`/mcp`).
//!
//! Layout:
//! - pure logic: [`authz`], [`email`], [`token`], [`handle`], [`ids`], [`ratelimit`];
//! - IO: [`sync`] (the sync engine on the vault store), [`moving`] (a vault's history archive, export and import), [`db`] (the account database), [`http`] (the axum API), [`server`] (serve and shut down),
//!   [`cli`] (the `allmend-server` command), [`config`], [`telemetry`].

pub mod authz;
pub mod catalogue;
pub mod cli;
pub mod clock;
pub mod config;
pub mod db;
pub mod email;
pub mod handle;
pub mod http;
pub mod ids;
pub mod live;
pub mod mcp;
pub mod moving;
pub mod oauth;
pub mod password;
pub mod ratelimit;
pub mod server;
pub mod sync;
pub mod telemetry;
pub mod token;
