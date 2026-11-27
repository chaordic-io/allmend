---
title: Local S3-compatible test store: SeaweedFS in Docker, not MinIO
date: 2026-11-25
kind: technical
decided-by: together
people: [product-owner]
area: [sync]
spec: ["3.5"]
tests: []
superseded-by:
---

## Trigger

"Local disk should be the thing for desktops and mobiles, such that we can point something like Claude Code at a folder. As for 1) lets use something we can test locally via docker. 2) yes, web client, desktop or mobile is just a choice of how to interact." (product owner, 2026-11-25) The S3 tests and local development need an S3-compatible store that runs in Docker and supports create-only conditional writes.

## Decision

SeaweedFS (`chrislusf/seaweedfs`, `server -s3`) is the S3 store for tests (through testcontainers) and local development. Its image tag is pinned by digest when the tests are written.

Checked on 2026-11-25 in this container with boto3 (scripts in the session scratchpad, recreated in step 1 of docs/proposals/sync-server.md as tests):

| Store (image, pulled 2026-11-25) | Second `If-None-Match: *` write | 16 concurrent writers × 50 keys | `start-after` listing |
|---|---|---|---|
| SeaweedFS (latest, built 2026-11-23) | 412 refused | 50/50 exactly one winner | correct |
| RustFS (latest, 2026-11-15) | 412 refused | 50/50 | correct |
| VersityGW (latest, 2026-11-10) | 412 refused | 50/50 | correct |

The probe and race tests run against SeaweedFS in the gate. The real-provider smoke test (docs/proposals/sync-server.md) checks the provider used in production.

## Alternatives turned down

- **MinIO:** `docker pull minio/minio` and `quay.io/minio/minio` were both refused on 2026-11-25; MinIO no longer publishes community images
- **RustFS:** passed every check, but it is younger; kept as the second choice
- **VersityGW:** passed, but it is a gateway in front of a filesystem rather than a store
- **Garage:** needs a configuration file and a cluster layout before it serves requests; not tested
