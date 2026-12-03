# syntax=docker/dockerfile:1
# The allmend-server container image (docs/spec/05-server.md "Deployment"). Build from the repository root:
#
#   docker build -f deploy/allmend-server/Dockerfile -t allmend-server .
#
# (`make image` streams only the files git knows about as the build context, so `target/` and
# `node_modules/` never reach the builder.)
#
# Base images are pinned by the digest of their multi-arch index, resolved on 2026-11-25. To bump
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
# them. The cache mounts keep the crate registry and build output between builds (BuildKit and Buildah).
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    rm -f rust-toolchain.toml \
 && rustc --version | grep -q '^rustc 1\.100\.1 ' \
 && cargo build --locked --release -p allmend-server \
 && install -D -m 0755 target/release/allmend-server /out/allmend-server \
 && install -d -m 0755 /out/data /out/etc

# Distroless: glibc, CA certificates, tzdata, no shell; runs as uid 65532 ("nonroot").
FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f
LABEL org.opencontainers.image.title="allmend-server" \
      org.opencontainers.image.description="Sync server for markdown task and note vaults" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later" \
      org.opencontainers.image.source="https://github.com/chaordic-io/allmend"
COPY --from=build /out/allmend-server /usr/local/bin/allmend-server
# The licence travels with the program (AGPL-3.0 section 4).
COPY LICENSE NOTICE /usr/share/doc/allmend-server/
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
