// SPDX-License-Identifier: AGPL-3.0-or-later
//! The harness itself against the real container engine: Postgres (also used by allmend-server's tests),
//! the address candidates, and container exec.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use test_support::{
    Container, ContainerSpec, POSTGRES_IMAGE, Postgres, accepts, answers_http, engine,
};

#[test]
fn postgres_starts_and_creates_databases() {
    let pg = Postgres::start();
    assert!(accepts(&pg.endpoint));
    let url = pg.create_database("harness_test");
    assert!(
        url.starts_with("postgres://vault:") && url.ends_with("/harness_test"),
        "{url}"
    );
    let listed = pg
        .container
        .exec("psql -U vault -h 127.0.0.1 -tAc 'SELECT datname FROM pg_database'");
    assert!(listed.lines().any(|l| l == "harness_test"), "{listed}");
    assert!(
        pg.container
            .candidates()
            .iter()
            .any(|c| c.ends_with(":5432"))
    );
    assert_ne!(engine().program(), "");
}

#[test]
fn containers_copy_files_in_and_are_removed_on_drop() {
    let container = Container::start(&ContainerSpec {
        image: POSTGRES_IMAGE.to_owned(),
        name_prefix: "vault-test-harness".to_owned(),
        port: 5432,
        env: vec![("POSTGRES_PASSWORD".into(), "x".into())],
        cmd: Vec::new(),
        files: vec![("/greeting.txt".into(), b"hello".to_vec())],
    });
    assert_eq!(container.exec("cat /greeting.txt"), "hello");
    let name = container.name.clone();
    // Regression: the image declares a data volume, which outlived the container until `rm -v`.
    let mounts = std::process::Command::new(engine().program())
        .args(["inspect", "-f", "{{range .Mounts}}{{.Name}} {{end}}", &name])
        .output()
        .unwrap();
    let volumes: Vec<String> = String::from_utf8_lossy(&mounts.stdout)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    assert_ne!(volumes, Vec::<String>::new(), "the image declares a volume");
    drop(container);
    for volume in &volumes {
        let inspected = std::process::Command::new(engine().program())
            .args(["volume", "inspect", volume])
            .output()
            .unwrap();
        assert!(
            !inspected.status.success(),
            "{volume} outlived its container"
        );
    }
    let listed = std::process::Command::new(engine().program())
        .args(["ps", "-a", "--format", "{{.Names}}"])
        .output()
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&listed.stdout)
            .lines()
            .any(|l| l == name)
    );
    assert!(!answers_http("127.0.0.1:1"));
    assert!(!accepts("no-such-host.invalid:1"));
}
