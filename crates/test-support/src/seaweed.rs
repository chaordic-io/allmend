// SPDX-License-Identifier: AGPL-3.0-or-later
//! `SeaweedFS` with its S3 API and one bucket
//! (docs/decisions/2026-11-25-local-s3-compatible-test-store-seaweedfs-in-docker-not-minio.md).

use std::time::{Duration, Instant};

use crate::engine::{Container, ContainerSpec, answers_http_from};

/// `chrislusf/seaweedfs:latest` pulled on 2026-11-25, pinned by its multi-arch index digest: the
/// image `deploy/compose.yml` ships (a test below keeps the two the same).
pub const SEAWEEDFS_IMAGE: &str = "docker.io/chrislusf/seaweedfs@sha256:7ca46aeae2f223b37e5d91593c17ab37738eec6df6ab69b48a0487f7643342b9";
/// The bucket every test uses.
pub const BUCKET: &str = "vaults";
/// The S3 access key (required when [`Seaweed::start`] enables authentication).
pub const ACCESS_KEY: &str = "vault-test";
/// The S3 secret key.
pub const SECRET_KEY: &str = "vault-test-secret";
/// The S3 port in the container.
pub const S3_PORT: u16 = 8333;

const S3_IDENTITIES: &str = r#"{"identities":[{"name":"vault","credentials":[{"accessKey":"vault-test","secretKey":"vault-test-secret"}],"actions":["Admin","Read","List","Tagging","Write"]}]}"#;

/// A running `SeaweedFS` (`server -s3`) with the bucket [`BUCKET`]; removed on drop.
#[derive(Debug)]
pub struct Seaweed {
    /// The container.
    pub container: Container,
    /// `http://host:port` of the S3 API, reachable from this process.
    pub endpoint: String,
    /// Whether S3 requests must be signed with [`ACCESS_KEY`] and [`SECRET_KEY`].
    pub auth: bool,
}

impl Seaweed {
    /// Starts `SeaweedFS`, with S3 authentication when `auth` (the identities file is copied in
    /// before the start), waits for the S3 API and creates the bucket.
    ///
    /// # Panics
    /// Without a container engine, or when `SeaweedFS` does not come up within 90 s.
    #[must_use]
    pub fn start(auth: bool) -> Self {
        let mut cmd = vec!["server".to_owned(), "-s3".to_owned()];
        let mut files = Vec::new();
        if auth {
            cmd.push("-s3.config=/s3.json".to_owned());
            files.push(("/s3.json".to_owned(), S3_IDENTITIES.as_bytes().to_vec()));
        }
        let container = Container::start(&ContainerSpec {
            image: SEAWEEDFS_IMAGE.to_owned(),
            name_prefix: "vault-test-seaweedfs".to_owned(),
            port: S3_PORT,
            cmd,
            files,
            ..ContainerSpec::default()
        });
        let endpoint = format!(
            "http://{}",
            container.reachable(Duration::from_secs(90), is_seaweed)
        );
        let script = format!("echo 's3.bucket.create -name {BUCKET}' | weed shell");
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            let out = container.exec(&script);
            if out.contains("created bucket") || out.contains("already exist") {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "could not create the bucket: {out}"
            );
            std::thread::sleep(Duration::from_millis(500));
        }
        Self {
            container,
            endpoint,
            auth,
        }
    }

    /// The `[storage.vaults]` table of an `allmend-server` config for this store under `prefix`.
    #[must_use]
    pub fn server_storage(&self, prefix: &str) -> String {
        format!(
            "[storage.vaults]\n{}\n",
            Self::server_storage_at(&self.endpoint, prefix)
        )
    }

    /// The body of a `[storage.vaults]` table (without its header) for a store at `endpoint`
    /// (this store, a proxy in front of it, or an address nothing listens on) under `prefix`,
    /// with this harness's credentials.
    #[must_use]
    pub fn server_storage_at(endpoint: &str, prefix: &str) -> String {
        format!(
            "kind = \"s3\"\nbucket = \"{BUCKET}\"\nendpoint = \"{endpoint}\"\nprefix = \"{prefix}\"\nallow_http = true\n\
             credentials = {{ access_key_id = \"{ACCESS_KEY}\", secret_access_key = \"{SECRET_KEY}\" }}"
        )
    }
}

/// Whether `addr` is a `SeaweedFS` S3 API: its answer names `SeaweedFS` as the server, so another
/// local process on the published port number is never taken for it.
#[must_use]
pub fn is_seaweed(addr: &str) -> bool {
    answers_http_from(addr, "SeaweedFS")
}

#[cfg(test)]
mod tests {
    // E2: the shipped compose file runs the store the tests ran against.
    #[test]
    fn the_compose_file_ships_the_tested_seaweedfs() {
        let compose = include_str!("../../../deploy/compose.yml");
        let shipped: Vec<&str> = compose
            .lines()
            .filter_map(|l| l.split_once("docker.io/chrislusf/seaweedfs"))
            .map(|(_, rest)| rest.trim())
            .collect();
        assert_eq!(
            shipped.len(),
            1,
            "one pinned line, reused by anchor: {shipped:?}"
        );
        assert!(
            super::SEAWEEDFS_IMAGE.ends_with(shipped[0]),
            "{} vs {}",
            super::SEAWEEDFS_IMAGE,
            shipped[0]
        );
    }
}
