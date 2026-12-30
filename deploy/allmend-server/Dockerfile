# syntax=docker/dockerfile:1
# The allmend-server container image (docs/spec/05-server.md "Deployment"). Build from the repository root:
#
#   docker build -f deploy/allmend-server/Dockerfile -t allmend-server .
#
# (`make image` streams only the files git knows about as the build context, so `target/` and
# `node_modules/` never reach the builder.)
#
# The image also ships the web app (R-3.8.19): its build, from the same sources, is served at `/`
# from /usr/share/allmend-server/web (`[web] dir` in the config; deploy/compose.yml sets it).
#
# Base images are pinned by the digest of their multi-arch index, resolved on 2026-11-25 (Node:
# 2026-12-22). To bump
# one, resolve the new digest (`docker buildx imagetools inspect <image>:<tag>`, or the registry's
# manifest endpoint) and update it here.

# Rust as in rust-toolchain.toml, on Debian 12 (the runtime's glibc). There is no official
# rust:1.100.1 image yet, so the 1.100.0 image installs 1.100.1 with rustup (minimal profile, no
# cross targets; rustup checks the download against the channel manifest). Once a
# rust:1.100.1-slim-bookworm image exists, use it and drop the install
# (docs/decisions/2026-11-30-rust-1-100-1-everywhere-the-server-image-installs-it-until-a.md).
FROM docker.io/library/rust:1.100.0-slim-bookworm@sha256:bb875b0f8ce726053e259034848c471840e96bfe591fd52556178ae9a05e6126 AS build
ENV RUSTUP_TOOLCHAIN=1.100.1
RUN rustup toolchain install 1.100.1 --profile minimal
WORKDIR /src
COPY . .
# rust-toolchain.toml also asks for the client cross targets (WASM, Android, iOS, ...); the server
# needs none of them, so build with the minimal toolchain installed above instead of downloading
# them. The cache mounts keep the crate registry and build output between builds (BuildKit and Buildah);
# the registry's are `sharing=locked`: the stages run side by side, and cargo's lock on it is outside
# the mount (deploy/smoke.test.sh).
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target \
    rm -f rust-toolchain.toml \
 && rustc --version | grep -q '^rustc 1\.100\.1 ' \
 && cargo build --locked --release -p allmend-server \
 && install -D -m 0755 target/release/allmend-server /out/allmend-server \
 && install -d -m 0755 /out/data /out/etc

# The web core (vault-core as WebAssembly, crates/vault-wasm and crates/pdf-wasm), built as `make
# wasm` builds it, beside the server: the wasm32 target, and wasm-bindgen's CLI at the version
# mise.toml pins (the one that matches the =0.2.130 library in Cargo.toml), from crates.io with its
# lockfile (crates.io checks each download against the index's checksum).
FROM docker.io/library/rust:1.100.0-slim-bookworm@sha256:bb875b0f8ce726053e259034848c471840e96bfe591fd52556178ae9a05e6126 AS wasm
ENV RUSTUP_TOOLCHAIN=1.100.1
RUN rustup toolchain install 1.100.1 --profile minimal --target wasm32-unknown-unknown
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    cargo install --locked wasm-bindgen-cli --version 0.2.130 --root /usr/local
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target \
    rm -f rust-toolchain.toml \
 && cargo build --locked -p vault-wasm -p pdf-wasm --profile wasm-release --target wasm32-unknown-unknown \
 && wasm-bindgen --target web --out-dir /out/vault-wasm/pkg target/wasm32-unknown-unknown/wasm-release/vault_wasm.wasm \
 && wasm-bindgen --target web --out-dir /out/pdf-wasm/pkg target/wasm32-unknown-unknown/wasm-release/pdf_wasm.wasm

# The web app (app/): `npm run build` (type check, then Vite) on Node as mise.toml pins it, with
# the packages each lockfile names (`npm ci`), over the web core built above.
FROM docker.io/library/node:26.13.1-bookworm-slim@sha256:0042e17d232a87a2cd485be1da7900fca4d10a4ad11b29e9285da1d2e54798c9 AS web
WORKDIR /src
COPY . .
COPY --from=wasm /out/vault-wasm/pkg crates/vault-wasm/pkg
COPY --from=wasm /out/pdf-wasm/pkg crates/pdf-wasm/pkg
RUN --mount=type=cache,target=/root/.npm \
    npm ci --prefix crates/vault-wasm/js --no-audit --no-fund \
 && npm ci --prefix app --no-audit --no-fund \
 && npm run --prefix app build \
 && test -f app/dist/index.html

# THIRD-PARTY-NOTICES.txt for what the image ships (R-3.8.19, as the desktop bundles' R-3.6.145):
# app/scripts/notices.ts `--for image` over the server's crates for the image's Linux platforms, the
# WebAssembly modules' crates and the web app's shipped npm packages, with their licence texts,
# checked against `cargo tree` and the lockfiles before it is written. cargo-about at the version
# mise.toml pins, from crates.io with its lockfile and its `cli` feature (without it `cargo install`
# builds no binary and still succeeds, so the version is checked); Node and the installed packages (`npm ci`
# above) come from the web stage. Node needs only glibc and libstdc++, which this image has.
FROM docker.io/library/rust:1.100.0-slim-bookworm@sha256:bb875b0f8ce726053e259034848c471840e96bfe591fd52556178ae9a05e6126 AS notices
ENV RUSTUP_TOOLCHAIN=1.100.1
RUN rustup toolchain install 1.100.1 --profile minimal
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    cargo install --locked cargo-about --features cli --version 0.9.3 --root /usr/local \
 && cargo about --version | grep -q '^cargo-about 0\.9\.3$'
COPY --from=web /usr/local/bin/node /usr/local/bin/node
WORKDIR /src
COPY . .
COPY --from=web /src/app/node_modules app/node_modules
COPY --from=web /src/crates/vault-wasm/js/node_modules crates/vault-wasm/js/node_modules
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    rm -f rust-toolchain.toml \
 && cd app \
 && node scripts/notices.ts --for image --out /out/THIRD-PARTY-NOTICES.txt \
 && test -s /out/THIRD-PARTY-NOTICES.txt

# Distroless: glibc, CA certificates, tzdata, no shell; runs as uid 65532 ("nonroot").
FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f
LABEL org.opencontainers.image.title="allmend-server" \
      org.opencontainers.image.description="Sync server for markdown task and note vaults" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later" \
      org.opencontainers.image.source="https://github.com/chaordic-io/allmend"
COPY --from=build /out/allmend-server /usr/local/bin/allmend-server
# The web app, served at / when the config's `[web] dir` names this folder (R-3.8.19).
COPY --from=web /src/app/dist /usr/share/allmend-server/web
# The licence travels with the program (AGPL-3.0 section 4), and the licences of the third-party
# code it includes with it (R-3.8.19).
COPY LICENSE NOTICE /usr/share/doc/allmend-server/
COPY --from=notices /out/THIRD-PARTY-NOTICES.txt /usr/share/doc/allmend-server/THIRD-PARTY-NOTICES.txt
# The SQLite account database lives here; mount a volume. The config is read from
# /etc/allmend-server/allmend-server.toml (or ALLMEND_SERVER_CONFIG).
COPY --from=build --chown=65532:65532 /out/data /var/lib/allmend-server
USER 65532:65532
VOLUME ["/var/lib/allmend-server"]
EXPOSE 8080
# allmend-server asks itself over loopback on its configured `listen` port: the image keeps no shell or
# HTTP client (distroless), so nothing in it can fetch or run tools.
HEALTHCHECK --interval=10s --timeout=3s --start-period=20s --retries=3 \
  CMD ["/usr/local/bin/allmend-server", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/allmend-server"]
CMD ["serve"]
