#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# One command to set up and start a self-hosted allmend-server from this checkout (deploy/README.md
# "Run it"): writes deploy/.env (random S3 keys the first time, then keeps them), builds the image,
# starts deploy/compose.yml and waits until the server is ready. Run it again to apply new settings
# or upgrade; the data stays in the compose project's volumes.
#
#   deploy/self-host.sh [--port N] [--public-url URL] [--bind ADDR] [--signup first-user|open] [--no-build]
#   deploy/self-host.sh stop     # stops the containers; the data stays
#   deploy/self-host.sh status
#
# Needs bash, git, and docker with the compose plugin (or podman: ALLMEND_DOCKER=podman).
# Bash 3.2 (macOS's /bin/bash) runs it. Tested by deploy/self-host.test.sh.
set -eu

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
env_file="${SELF_HOST_ENV:-$here/.env}"
wait_seconds="${SELF_HOST_WAIT_SECONDS:-180}"
docker="${ALLMEND_DOCKER:-docker}"
image_default="allmend-server:local"
# The compose project's name: compose.yml's `name`, unless COMPOSE_PROJECT_NAME overrides it.
project="${COMPOSE_PROJECT_NAME:-allmend}"

die() { echo "self-host: $*" >&2; exit 1; }

usage() {
  sed -n '3,13p' "$0" | sed 's/^# \{0,1\}//'
}

# env_get <key>: the key's value in the env file, empty when unset.
env_get() {
  [ -f "$env_file" ] || return 0
  sed -n "s/^$1=//p" "$env_file" | tail -n 1
}

# env_set <key> <value>: replaces the key's line, or appends one; every other line stays. The
# file holds the store's keys, so only its owner reads it.
env_set() {
  tmp="$env_file.tmp.$$"
  (umask 077 && : >"$tmp")
  awk -v k="$1" -v v="$2" '
    BEGIN { done = 0 }
    index($0, k "=") == 1 { if (!done) { print k "=" v; done = 1 }; next }
    { print }
    END { if (!done) print k "=" v }
  ' "$env_file" >"$tmp"
  mv "$tmp" "$env_file"
}

# random_hex <bytes>: that many random bytes as hex.
random_hex() {
  od -An -tx1 -N"$1" /dev/urandom | tr -d ' \n'
}

compose() {
  "$docker" compose -f "$here/compose.yml" --env-file "$env_file" "$@"
}

# port_open <port>: something accepts connections on this computer's loopback port.
port_open() {
  (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}

command="up"
port=""
public_url=""
bind=""
signup=""
build=1
while [ $# -gt 0 ]; do
  case "$1" in
    up | stop | status) command="$1" ;;
    --port) [ $# -ge 2 ] || die "--port needs a value"; port="$2"; shift ;;
    --port=*) port="${1#--port=}" ;;
    --public-url) [ $# -ge 2 ] || die "--public-url needs a value"; public_url="$2"; shift ;;
    --public-url=*) public_url="${1#--public-url=}" ;;
    --bind) [ $# -ge 2 ] || die "--bind needs a value"; bind="$2"; shift ;;
    --bind=*) bind="${1#--bind=}" ;;
    --signup) [ $# -ge 2 ] || die "--signup needs a value"; signup="$2"; shift ;;
    --signup=*) signup="${1#--signup=}" ;;
    --no-build) build=0 ;;
    -h | --help) usage; exit 0 ;;
    *) die "unknown argument '$1' (see --help)" ;;
  esac
  shift
done

command -v "$docker" >/dev/null 2>&1 || die "'$docker' not found: install Docker with the compose plugin, or set ALLMEND_DOCKER=podman"

case "$command" in
  stop)
    [ -f "$env_file" ] || die "$env_file does not exist: nothing was set up"
    compose stop
    echo "Stopped. The data stays in the volumes; start again with deploy/self-host.sh."
    exit 0 ;;
  status)
    [ -f "$env_file" ] || die "$env_file does not exist: nothing was set up"
    compose ps
    exit 0 ;;
esac

if [ -n "$port" ]; then
  case "$port" in
    '' | *[!0-9]*) die "--port must be a number from 1 to 65535, not '$port'" ;;
  esac
  [ "$port" -ge 1 ] && [ "$port" -le 65535 ] || die "--port must be a number from 1 to 65535, not '$port'"
fi
case "$signup" in
  '' | first-user | open) ;;
  *) die "--signup must be first-user or open, not '$signup'" ;;
esac
case "$public_url" in
  '' | http://* | https://*) ;;
  *) die "--public-url must start with http:// or https://, not '$public_url'" ;;
esac

# The env file: made from the example the first time, with fresh keys; afterwards only what the
# arguments name changes, and the keys are kept (SeaweedFS's identity is made from them).
if [ ! -f "$env_file" ]; then
  (umask 077 && cp "$here/.env.example" "$env_file")
  env_set ALLMEND_SERVER_PUBLIC_URL ""
  echo "Wrote $env_file"
fi
[ -n "$(env_get S3_ACCESS_KEY)" ] || env_set S3_ACCESS_KEY "$(random_hex 16)"
[ -n "$(env_get S3_SECRET_KEY)" ] || env_set S3_SECRET_KEY "$(random_hex 32)"

old_port="$(env_get ALLMEND_SERVER_PORT)"
[ -n "$old_port" ] || old_port=8080
[ -n "$port" ] || port="$old_port"
env_set ALLMEND_SERVER_PORT "$port"
[ -z "$bind" ] || env_set ALLMEND_SERVER_BIND "$bind"
[ -z "$signup" ] || env_set ALLMEND_SERVER_SIGNUP "$signup"
# The public URL: the one given; else the one set, following a new port while it is this
# computer's own address; else this computer's own address.
current_url="$(env_get ALLMEND_SERVER_PUBLIC_URL)"
if [ -z "$public_url" ]; then
  case "$current_url" in
    '' | "http://localhost:$old_port" | "http://127.0.0.1:$old_port") public_url="http://localhost:$port" ;;
    *) public_url="$current_url" ;;
  esac
fi
env_set ALLMEND_SERVER_PUBLIC_URL "$public_url"
chmod 600 "$env_file"

image="$(env_get ALLMEND_SERVER_IMAGE)"
[ -n "$image" ] || image="$image_default"

# The port: refused when another program holds it, so the server doesn't fail half-started.
if port_open "$port" && [ -z "$(compose ps -q --status running allmend-server 2>/dev/null)" ]; then
  die "port $port is taken by another program on this computer: choose another with --port"
fi

if [ "$build" -eq 1 ]; then
  echo "Building $image (the first build takes several minutes)..."
  # Only the files git knows about, as `make image` sends them; the Dockerfile is named by its
  # path inside that context, not on this computer.
  git -C "$root" ls-files -z -co --exclude-standard \
    | (cd "$root" && tar --null -T - --ignore-failed-read -cf - 2>/dev/null) \
    | (cd "$root" && "$docker" build -f deploy/allmend-server/Dockerfile -t "$image" -) \
    || die "building $image failed"
fi

compose up -d || die "starting the containers failed (deploy/self-host.sh status shows them)"

echo "Waiting for the server on port $port..."
waited=0
# Asked inside the container, with the compose health check's own command: the published port is
# on the host's loopback, which a shell in another container (or VM) doesn't reach.
until compose exec -T allmend-server /usr/local/bin/allmend-server healthcheck --path /readyz >/dev/null 2>&1; do
  if [ "$waited" -ge "$wait_seconds" ]; then
    compose logs --tail 40 allmend-server >&2 || true
    die "the server was not ready after ${wait_seconds}s (its last log lines are above)"
  fi
  sleep 2
  waited=$((waited + 2))
done

cat <<DONE

allmend-server is running.
  Address:  $public_url   (this computer: http://localhost:$port)
  Sign-up:  $(env_get ALLMEND_SERVER_SIGNUP)  (the first account you create is the operator)
  Settings: $env_file
  Data:     the volumes ${project}_allmend-server-data (accounts) and ${project}_seaweedfs-data (vaults)

Next: in the desktop app, Settings -> Accounts -> Sign in to a server, with the address above;
create your account, then Settings -> Vaults -> Upload to server... for an existing vault.
Stop with: deploy/self-host.sh stop
DONE
