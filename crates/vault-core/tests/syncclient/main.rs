// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync client (`docs/SPEC.md` 3.4.1): its state machine under random interleavings against
//! the in-process server, and end to end against a real `allmend-server` on a real S3 store (E5).

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod account;
mod e2e;
mod props;
