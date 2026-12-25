// SPDX-License-Identifier: AGPL-3.0-or-later
//! Postgres for tests: one server, a fresh database per test.

use std::time::{Duration, Instant};

use crate::engine::{Container, ContainerSpec, speaks_postgres};

/// `postgres:17-alpine` (17.12), pinned by its multi-arch index digest.
pub const POSTGRES_IMAGE: &str = "docker.io/library/postgres:17-alpine@sha256:f9cf3e1f0066f0eb0c48707d864f0ac5941e9ff454a072077d97a4d278d07d73";
const USER: &str = "vault";
/// The password of the test user, in every URL [`Postgres::url`] gives (tests check that it never
/// reaches the logs).
pub const PASSWORD: &str = "vault-test";

/// A running Postgres; removed on drop.
#[derive(Debug)]
pub struct Postgres {
    /// The container.
    pub container: Container,
    /// `host:port`, reachable from this process.
    pub endpoint: String,
}

impl Postgres {
    /// Starts Postgres (no fsync, 1000 connections) and waits until it accepts connections.
    ///
    /// # Panics
    /// Without a container engine, or when Postgres is not ready within 90 s.
    #[must_use]
    pub fn start() -> Self {
        let container = Container::start(&ContainerSpec {
            image: POSTGRES_IMAGE.to_owned(),
            name_prefix: "vault-test-postgres".to_owned(),
            port: 5432,
            env: vec![
                ("POSTGRES_USER".into(), USER.into()),
                ("POSTGRES_PASSWORD".into(), PASSWORD.into()),
            ],
            cmd: ["postgres", "-c", "max_connections=1000", "-c", "fsync=off"]
                .map(str::to_owned)
                .to_vec(),
            files: Vec::new(),
        });
        let deadline = Instant::now() + Duration::from_secs(90);
        while !container
            .exec(&format!("pg_isready -h 127.0.0.1 -U {USER} && echo ready"))
            .ends_with("ready")
        {
            assert!(Instant::now() < deadline, "Postgres did not become ready");
            std::thread::sleep(Duration::from_millis(250));
        }
        let endpoint = container.reachable(Duration::from_secs(30), speaks_postgres);
        Self {
            container,
            endpoint,
        }
    }

    /// The connection URL of `database`.
    #[must_use]
    pub fn url(&self, database: &str) -> String {
        format!("postgres://{USER}:{PASSWORD}@{}/{database}", self.endpoint)
    }

    /// Creates the database `name` and returns its URL.
    ///
    /// # Panics
    /// When `psql` fails.
    #[must_use]
    pub fn create_database(&self, name: &str) -> String {
        let out = self.container.exec(&format!(
            "psql -U {USER} -h 127.0.0.1 -c 'CREATE DATABASE \"{name}\"' && echo created"
        ));
        assert!(
            out.ends_with("created"),
            "could not create database {name}: {out}"
        );
        self.url(name)
    }
}
