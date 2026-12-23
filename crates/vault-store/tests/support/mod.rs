// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test support: `SeaweedFS` in Docker or Podman (E5, through `test-support`), a proxy that
//! strips `If-None-Match` (`test_support::Proxy`), a guard that fails tests on error logs, and
//! change builders.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use jiff::Timestamp;
use tracing::Level;
use tracing_subscriber::layer::SubscriberExt;
use vault_store::{
    BlobHash, Change, Credentials, Op, Rev, S3Config, Secret, Store, VaultId, VaultPath, VaultStore,
};

pub use test_support::{ACCESS_KEY, BUCKET, SECRET_KEY};

static ERRORS: AtomicUsize = AtomicUsize::new(0);

struct CountErrors;

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for CountErrors {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if *event.metadata().level() == Level::ERROR {
            ERRORS.fetch_add(1, Ordering::SeqCst);
        }
    }
}

/// Installs the error-log counter (once per test binary).
pub fn init_logs() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let subscriber = tracing_subscriber::registry().with(CountErrors);
        tracing::subscriber::set_global_default(subscriber).unwrap();
    });
}

/// Fails when anything logged at error level (E9: tests fail on error logs they did not
/// expect; none of these tests expects one).
pub fn assert_no_error_logs() {
    assert_eq!(
        ERRORS.load(Ordering::SeqCst),
        0,
        "unexpected error-level log events"
    );
}

/// A running `SeaweedFS` with its S3 API and a bucket (`test_support::Seaweed`). The container
/// is removed on drop.
pub struct Seaweed {
    inner: test_support::Seaweed,
    /// `http://host:port` of the S3 API, reachable from this process.
    pub endpoint: String,
    pub auth: bool,
}

/// Starts `SeaweedFS` (`server -s3`), with S3 authentication when `auth`. Fails the test when
/// no container engine is available: these tests never skip.
pub async fn seaweed(auth: bool) -> Seaweed {
    init_logs();
    let inner = tokio::task::spawn_blocking(move || test_support::Seaweed::start(auth))
        .await
        .unwrap();
    Seaweed {
        endpoint: inner.endpoint.clone(),
        auth,
        inner,
    }
}

impl Seaweed {
    /// The store configuration for this `SeaweedFS`.
    pub fn config(&self, prefix: &str) -> S3Config {
        let mut cfg = S3Config::new(&self.endpoint, BUCKET);
        cfg.allow_http = true;
        prefix.clone_into(&mut cfg.prefix);
        cfg.credentials = Some(Credentials {
            access_key_id: ACCESS_KEY.to_owned(),
            secret_access_key: Secret::new(SECRET_KEY),
            session_token: None,
        });
        cfg
    }

    /// A connected store (probe passed).
    pub async fn store(&self, prefix: &str) -> Store {
        Store::connect(&self.config(prefix)).await.unwrap()
    }

    /// A raw S3 client on the same bucket, for injecting faults behind the store's back.
    pub fn raw(&self) -> object_store::aws::AmazonS3 {
        object_store::aws::AmazonS3Builder::new()
            .with_endpoint(&self.endpoint)
            .with_bucket_name(BUCKET)
            .with_region("us-east-1")
            .with_allow_http(true)
            .with_access_key_id(ACCESS_KEY)
            .with_secret_access_key(SECRET_KEY)
            .build()
            .unwrap()
    }

    pub fn id(&self) -> &str {
        &self.inner.container.name
    }
}

/// A proxy in front of `upstream` (`http://host:port`) that drops the `If-None-Match` header
/// from every request: a store that ignores conditional writes. Returns its endpoint.
pub async fn strip_if_none_match_proxy(upstream: &str) -> String {
    test_support::Proxy::start(upstream, &["if-none-match"])
        .await
        .endpoint
}

pub fn path(s: &str) -> VaultPath {
    s.parse().unwrap()
}

pub fn vault_id(s: &str) -> VaultId {
    s.parse().unwrap()
}

pub fn rev(n: u64) -> Rev {
    Rev::new(n).unwrap()
}

/// A change at `n` by `actor` on `device`.
pub fn change_at(n: u64, device: &str, timestamp: Timestamp, ops: Vec<Op>) -> Change {
    Change {
        rev: rev(n),
        parent: rev(n - 1),
        actor: "user:tester".parse().unwrap(),
        device: Some(device.parse().unwrap()),
        timestamp,
        ops,
        client_change_id: None,
        coauthors: Vec::new(),
        session: None,
    }
}

pub fn change(n: u64, device: &str, ops: Vec<Op>) -> Change {
    change_at(n, device, Timestamp::now(), ops)
}

/// A put of `hash` at `p`, over `base` (None for a new file).
pub fn put(p: &str, hash: BlobHash, base: Option<BlobHash>) -> Op {
    Op::Put {
        path: path(p),
        hash,
        base_hash: base,
    }
}

/// Uploads `content` as a blob and returns its hash.
pub async fn blob(vault: &VaultStore, content: &str) -> BlobHash {
    let hash = BlobHash::of(content.as_bytes());
    vault
        .put_blob(&hash, content.as_bytes().to_vec())
        .await
        .unwrap();
    hash
}

/// A fresh, created vault.
pub async fn new_vault(store: &Store, id: &str) -> VaultStore {
    let vault = store.vault(vault_id(id));
    vault.create(Timestamp::now()).await.unwrap();
    vault
}
