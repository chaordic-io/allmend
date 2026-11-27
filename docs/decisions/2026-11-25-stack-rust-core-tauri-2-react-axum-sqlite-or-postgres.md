---
title: Stack: Rust core, Tauri 2, React, axum, SQLite or Postgres
date: 2026-11-25
kind: technical
decided-by: together
people: [product-owner]
area: [stack]
spec: ["4"]
tests: []
superseded-by:
---

## Trigger

Bootstrap batch 2. The product owner confirmed the proposed stack and chose React for the UI.

## Decision

Part by part, with the selection criteria from /discipline:stack:
- **Core (`vault-core`), Rust:** parser and writer for the vault format, index (SQLite), query engine, 3-way merge, sync client, MCP tools. Compiled natively for desktop, mobile, CLI and server, and to WASM for the web. One implementation of the format everywhere: E2 (one source of truth per contract), S2 (few moving parts), S3 (strict static types).
- **Shells, Tauri 2:** desktop (Linux, macOS, Windows), iOS and Android from one TypeScript frontend, and the core is linked in natively. S1 (fits every platform the product needs), S2.
- **UI, TypeScript + React + CodeMirror 6:** React for its ecosystem and familiarity to contributors and agents (S1, S4). CodeMirror 6 for the live-preview markdown editor.
- **Web client:** the same React app, with the core as WASM, files in OPFS and SQLite-WASM for the index.
- **Server (`vaultd`), Rust + axum:** sync API, remote MCP, auth. Metadata in SQLite (self-host) or Postgres (SaaS); blobs on local disk or S3-compatible storage (product decision). S5 (operable: one binary).
- **CLI (`vault`), Rust,** on the core.
- **Tooling:** mise pins every tool (mise.toml); GitHub Actions runs `make check`; tests use cargo test, cargo-llvm-cov, proptest and cargo-fuzz for the parser and merge, testcontainers-rs for Postgres and MinIO, Vitest and fast-check for the UI, Playwright for end-to-end; cargo-audit, cargo-deny, npm audit and jscpd in the gate.

Hard for an engineering principle: E5 on mobile (testing the Tauri mobile shells against real devices needs emulators in CI); E8 (built for its users) depends on Tauri's per-OS webviews (WebKitGTK, WKWebView, WebView2), so UI tests run on all three desktop OSes.

## Alternatives turned down

- **Electron for desktop:** a bundled Chromium per app is heavy, and it gives no mobile story
- **React Native / Expo for mobile and desktop:** desktop support is weaker, and the Rust core would need a separate bridge on every platform
- **Capacitor for mobile:** kept as the fallback if Tauri mobile proves too immature (risk noted)
- **SolidJS or Svelte 5 for the UI:** offered; the product owner chose React
- **A Go or TypeScript server:** would mean reimplementing the format and merge outside the Rust core, breaking E2
