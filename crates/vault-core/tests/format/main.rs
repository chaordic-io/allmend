// SPDX-License-Identifier: AGPL-3.0-or-later
//! Integration tests of the vault format layer (`docs/SPEC.md` section 3.1): the golden corpus
//! in `golden/` and the property tests. Test names carry the rule IDs they pin.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod golden;
mod props;
mod table_props;
