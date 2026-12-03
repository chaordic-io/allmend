// SPDX-License-Identifier: AGPL-3.0-or-later
//! The conditional-write probe against `SeaweedFS` and against a store that ignores
//! `If-None-Match` (R-3.5.8), and the configuration on a real store (R-3.5.12).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod support;

use futures_util::TryStreamExt;
use object_store::ObjectStore;

use support::{assert_no_error_logs, seaweed, strip_if_none_match_proxy};
use vault_store::{Credentials, Secret, Store, StoreError};

/// R-3.5.8: `SeaweedFS` refuses the second create-only write, so the probe passes and the probe
/// key is removed again.
#[tokio::test(flavor = "multi_thread")]
async fn probe_passes_on_seaweedfs() {
    let sw = seaweed(true).await;
    let store = sw.store("p").await;
    store.probe().await.unwrap();
    let left: Vec<_> = sw.raw().list(None).try_collect().await.unwrap();
    assert!(left.is_empty(), "probe keys left behind: {left:?}");
    assert_no_error_logs();
}

/// R-3.5.8: a store that accepts both writes (here `SeaweedFS` behind a proxy that drops the
/// header) is refused: no `Store` is returned.
#[tokio::test(flavor = "multi_thread")]
async fn probe_refuses_a_store_that_ignores_if_none_match() {
    let sw = seaweed(false).await;
    let proxy = strip_if_none_match_proxy(&sw.endpoint).await;
    let mut cfg = sw.config("p");
    cfg.endpoint = proxy;
    let err = Store::connect(&cfg).await.unwrap_err();
    assert!(
        matches!(err, StoreError::ConditionalWritesUnsupported),
        "{err:?}"
    );
    // The same SeaweedFS without the proxy passes.
    Store::connect(&sw.config("p")).await.unwrap();
    assert_no_error_logs();
}

/// R-3.5.12: wrong credentials are refused by the store; a plain-HTTP endpoint needs
/// `allow_http`.
#[tokio::test(flavor = "multi_thread")]
async fn configuration_is_checked() {
    let sw = seaweed(true).await;
    let mut cfg = sw.config("p");
    cfg.credentials = Some(Credentials {
        access_key_id: support::ACCESS_KEY.to_owned(),
        secret_access_key: Secret::new("wrong"),
        session_token: None,
    });
    let err = Store::connect(&cfg).await.unwrap_err();
    assert!(matches!(err, StoreError::Backend(_)), "{err:?}");
    assert!(!format!("{err:?}{err}").contains(support::SECRET_KEY));

    let mut cfg = sw.config("p");
    cfg.allow_http = false;
    let err = Store::connect(&cfg).await.unwrap_err();
    assert!(matches!(err, StoreError::Config(_)), "{err}");
    assert_no_error_logs();
}
