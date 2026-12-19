#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Smoke test of the self-hosting setup (deploy/compose.yml) through allmend-server's HTTP API:
# sign up → device login → create vault → push a change with a blob → pull it → a second device
# sees it → an agent token scoped to another vault is refused → `allmend-server verify` → tear down.
#
#   deploy/smoke.sh [image]        # default image: allmend-server:local (build it with `make image`)
#
# Needs bash, curl, sha256sum and `docker compose` (Docker, or Podman behind the Docker API).
# Each run uses its own compose project and volumes and removes them at the end.
set -euo pipefail

IMAGE="${1:-allmend-server:local}"
HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=deploy/bounded.sh
. "$HERE/bounded.sh"
PROJECT="allmend-server-smoke-$(date +%s)-$$"
export ALLMEND_SERVER_IMAGE="$IMAGE"
export ALLMEND_SERVER_PUBLIC_URL="http://localhost"
export ALLMEND_SERVER_SIGNUP="first-user"
export ALLMEND_SERVER_LOG="info"
export S3_ACCESS_KEY="smoke-$(head -c 8 /dev/urandom | od -An -tx1 | tr -d ' \n')"
export S3_SECRET_KEY="$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')"
export S3_BUCKET="vaults"
# compose.yml publishes allmend-server on the host's loopback only (deploy/README.md), and the smoke test
# keeps that default: a fresh `first-user` server is never published beyond loopback. From inside
# a container next to the stack (the dev sandbox, or a containerised CI job) the host's loopback
# is out of reach, so that container joins the stack's own network for the run and reaches
# allmend-server at its container address (see "start" below).
IN_CONTAINER=""
if [ -e /run/.containerenv ] || [ -e /.dockerenv ]; then IN_CONTAINER=1; fi
JOINED=""

compose() { docker compose -f "$HERE/compose.yml" -p "$PROJECT" "$@"; }
T0=$(date +%s.%N)
step() { printf '[%6.1fs] %s\n' "$(awk -v a="$(date +%s.%N)" -v b="$T0" 'BEGIN{print a-b}')" "$*"; }
fail() { echo "SMOKE FAILED: $*" >&2; exit 1; }

TMP=$(mktemp -d)
cleanup() {
  status=$?
  if [ "$status" -ne 0 ]; then
    echo "--- allmend-server logs ---" >&2
    compose logs --no-color allmend-server seaweedfs-init 2>&1 | tail -n 60 >&2 || true
  fi
  if [ -n "$JOINED" ]; then docker network disconnect "$JOINED" "$(hostname)" >/dev/null 2>&1 || true; fi
  compose down -v --remove-orphans >/dev/null 2>&1 || true
  rm -rf "$TMP"
  step "torn down (exit $status)"
}
trap cleanup EXIT

# --- deploy/.env.example names exactly the variables compose.yml reads ------------------------
# The smoke test exports its own variables, so without this check a renamed or missing variable
# in the template operators copy (deploy/README.md) would go unnoticed.
step "check deploy/.env.example matches compose.yml"
# `$${VAR}` in compose.yml is a literal `${VAR}` for the container's shell, not a compose variable.
compose_vars=$(grep -o '[^$]\${[A-Z_][A-Z0-9_]*' "$HERE/compose.yml" | sed 's/.*{//' | sort -u)
example_vars=$(grep -E '^[A-Z_][A-Z0-9_]*=' "$HERE/.env.example" | cut -d= -f1 | sort -u)
[ -n "$compose_vars" ] || fail "found no variables in deploy/compose.yml"
[ "$compose_vars" = "$example_vars" ] || fail "deploy/.env.example does not match deploy/compose.yml:
$(diff <(echo "$compose_vars") <(echo "$example_vars") || true)"

# --- the example config parses (it is not used by compose) -----------------------------------
step "check deploy/allmend-server.toml parses"
cid=$(docker create --entrypoint /usr/local/bin/allmend-server "$IMAGE" --config /tmp/example.toml migrate)
docker cp "$HERE/allmend-server.toml" "$cid:/tmp/example.toml" >/dev/null
# `migrate` loads the config first (exit 2 on a config error), then migrates a fresh SQLite file.
# Not `docker start -a`: behind the Docker API, Podman 5.7 can leave the attach open after the
# container has exited, and the smoke then hangs for ever (seen 2026-12-09). `docker wait` returns
# the exit code once the container stops, and is bounded in case it never does (deploy/bounded.sh:
# macOS has no `timeout`). A failed start or wait is reported as such, and the container is
# removed whatever happened.
wait_s="${SMOKE_WAIT_SECONDS:-300}"
rc=""
docker start "$cid" >/dev/null || rc="? (docker start failed)"
if [ -z "$rc" ]; then
  wait_status=0
  rc=$(bounded "$wait_s" docker wait "$cid") || wait_status=$?
  case "$wait_status" in
    0) ;;
    124) rc="no exit within ${wait_s}s" ;;
    *) rc="? (docker wait failed with status $wait_status)" ;;
  esac
fi
docker logs "$cid" >"$TMP/example.log" 2>&1 || true
docker rm -f "$cid" >/dev/null
[ "$rc" = 0 ] || fail "deploy/allmend-server.toml: allmend-server migrate exited $rc: $(cat "$TMP/example.log")"

# --- start ------------------------------------------------------------------------------------
# Rootless Podman can race when publishing host ports; try a few random ones.
for attempt in 1 2 3 4 5; do
  export ALLMEND_SERVER_PORT=$(( 20000 + RANDOM % 20000 ))
  step "compose up (project $PROJECT, port $ALLMEND_SERVER_PORT, attempt $attempt)"
  if out=$(compose up -d 2>&1); then break; fi
  echo "$out" | tail -n 5
  case "$out" in *"address already in use"*) compose down -v >/dev/null 2>&1 || true ;; *) fail "compose up" ;; esac
  [ "$attempt" -lt 5 ] || fail "no free port"
done

# Inside a container: join the stack's network (only this container, only for the run), so the
# allmend-server container's own address answers without publishing anything beyond loopback.
container=$(compose ps -q allmend-server)
network=$(docker inspect -f '{{range $k, $v := .NetworkSettings.Networks}}{{$k}} {{end}}' "$container" | awk '{print $1}')
if [ -n "$IN_CONTAINER" ] && docker inspect "$(hostname)" >/dev/null 2>&1; then
  if docker network connect "$network" "$(hostname)" >/dev/null 2>&1; then JOINED="$network"; fi
fi
# Find an address that answers from here: localhost (a host), the Podman gateway or
# host.docker.internal (a container whose host loopback forwards), else allmend-server's own address on
# the stack's network.
ip=$(docker inspect -f "{{(index .NetworkSettings.Networks \"$network\").IPAddress}}" "$container")
BASE=""
for i in $(seq 1 90); do
  for candidate in "http://127.0.0.1:$ALLMEND_SERVER_PORT" "http://host.docker.internal:$ALLMEND_SERVER_PORT" \
                   "http://10.88.0.1:$ALLMEND_SERVER_PORT" "http://$ip:8080"; do
    if curl -fsS -m 2 "$candidate/readyz" >/dev/null 2>&1; then BASE="$candidate"; break 2; fi
  done
  sleep 1
done
[ -n "$BASE" ] || fail "allmend-server never became ready"
step "ready at $BASE"

# --- helpers ----------------------------------------------------------------------------------
# api METHOD PATH TOKEN [BODY] → prints the body; the HTTP status is `code`.
api() {
  local method=$1 path=$2 token=$3 body=${4:-}
  local args=(-sS -m 20 -o "$TMP/body" -w '%{http_code}' -X "$method" "$BASE$path")
  [ -z "$token" ] || args+=(-H "Authorization: Bearer $token")
  [ -z "$body" ] || args+=(-H 'Content-Type: application/json' --data-binary "$body")
  curl "${args[@]}" > "$TMP/code"
  cat "$TMP/body"
}
# The status of the last request (a file, since `api` often runs in a command substitution).
code() { cat "$TMP/code"; }
expect() { [ "$(code)" = "$1" ] || fail "$2: expected HTTP $1, got $(code): $(cat "$TMP/body")"; }
# field NAME: the first string value of "NAME" in the JSON on stdin.
field() { grep -o "\"$1\":\"[^\"]*\"" | sed -n 1p | cut -d'"' -f4; }

EMAIL="owner@example.com"
PASSWORD="correct horse battery staple"

# --- the critical path ------------------------------------------------------------------------
api POST /auth/signup "" "{\"email\":\"$EMAIL\",\"password\":\"$PASSWORD\"}" >/dev/null
expect 201 "sign up"; step "signed up"

TOKEN_A=$(api POST /auth/login "" "{\"email\":\"$EMAIL\",\"password\":\"$PASSWORD\",\"device_name\":\"laptop\"}" | field token)
expect 200 "login (laptop)"; [ -n "$TOKEN_A" ] || fail "no device token"; step "logged in: device token for laptop"

VAULT=$(api POST /vaults "$TOKEN_A" '{"name":"Smoke"}' | field id)
expect 201 "create vault"; step "created vault $VAULT"
OTHER=$(api POST /vaults "$TOKEN_A" '{"name":"Other"}' | field id)
expect 201 "create second vault"

printf '# Inbox\n\n- [ ] smoke test the deployment @id(t-smk1)\n' > "$TMP/note.md"
HASH=$(sha256sum "$TMP/note.md" | cut -d' ' -f1)
curl -sS -m 20 -o "$TMP/body" -w '%{http_code}' -X PUT -H "Authorization: Bearer $TOKEN_A" \
  -H 'Content-Type: application/octet-stream' --data-binary "@$TMP/note.md" "$BASE/vaults/$VAULT/blobs/$HASH" > "$TMP/code"
expect 204 "upload blob"
REV=$(api POST "/vaults/$VAULT/changes" "$TOKEN_A" \
  "{\"ops\":[{\"op\":\"put\",\"path\":\"Inbox.md\",\"hash\":\"$HASH\",\"base_hash\":null}],\"client_change_id\":\"smoke-1\"}" \
  | grep -o '"rev":[0-9]*' | cut -d: -f2)
expect 201 "push change"; [ "$REV" = "1" ] || fail "expected rev 1, got $REV"; step "pushed rev $REV with blob ${HASH:0:12}…"

api GET "/vaults/$VAULT/changes?since=0" "$TOKEN_A" > "$TMP/changes"
expect 200 "pull changes"
grep -q "$HASH" "$TMP/changes" && grep -q '"Inbox.md"' "$TMP/changes" || fail "pull lacks the change"
step "pulled the change back"

TOKEN_B=$(api POST /auth/login "" "{\"email\":\"$EMAIL\",\"password\":\"$PASSWORD\",\"device_name\":\"phone\"}" | field token)
expect 200 "login (phone)"
api GET "/vaults/$VAULT/changes?since=0" "$TOKEN_B" | grep "$HASH" >/dev/null || fail "second device does not see the change"
expect 200 "pull (phone)"
api GET "/vaults/$VAULT/blobs/$HASH" "$TOKEN_B" > "$TMP/fetched"
expect 200 "fetch blob (phone)"
cmp -s "$TMP/note.md" "$TMP/fetched" || fail "the blob came back different"
step "second device token sees the change and its content"

AGENT=$(api POST /agent-tokens "$TOKEN_A" "{\"name\":\"smoke-agent\",\"role\":\"editor\",\"vault_ids\":[\"$OTHER\"]}" | field token)
expect 201 "create agent token"
api GET "/vaults/$OTHER/head" "$AGENT" >/dev/null
expect 200 "agent token in its own vault"
api GET "/vaults/$VAULT/changes?since=0" "$AGENT" >/dev/null
case "$(code)" in 403|404) ;; *) fail "agent token scoped to another vault read this one (HTTP $(code))";; esac
api POST "/vaults/$VAULT/changes" "$AGENT" '{"ops":[]}' >/dev/null
case "$(code)" in 403|404) ;; *) fail "agent token scoped to another vault wrote this one (HTTP $(code))";; esac
step "agent token scoped to another vault is refused (HTTP $(code))"

REPORT=$(compose exec -T allmend-server /usr/local/bin/allmend-server verify "$VAULT" 2>/dev/null) || fail "allmend-server verify: $REPORT"
step "allmend-server verify: $REPORT"

# E9: the happy path logs no errors.
if compose logs --no-color allmend-server 2>&1 | grep '"level":"ERROR"' >/dev/null; then fail "allmend-server logged an error"; fi
step "no error-level log lines"

step "SMOKE PASSED"
