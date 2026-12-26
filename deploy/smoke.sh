#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Smoke test of the self-hosting setup (deploy/compose.yml) through allmend-server's HTTP API, after
# checking the image's example config and its THIRD-PARTY-NOTICES.txt: sign up → device login → create vault → push a change with a blob → pull it → a second device
# sees it → an agent token scoped to another vault is refused → the web app served at `/` → a
# cookie sign-in and one sync round with it → an agent on the server completes a task through
# `/mcp` → `allmend-server verify` → the vault moved with its history (export, then import) →
# tear down.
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

# --- deploy/.env.example names exactly the variables the compose files read -------------------
# The smoke test exports its own variables, so without this check a renamed or missing variable
# in the template operators copy (deploy/README.md) would go unnoticed. The template serves
# compose.yml and the data-folder override on top of it (compose.data-dir.yml), so both count.
step "check deploy/.env.example matches the compose files"
# `$${VAR}` in compose.yml is a literal `${VAR}` for the container's shell, not a compose variable.
compose_vars=$(cat "$HERE/compose.yml" "$HERE/compose.data-dir.yml" | grep -o '[^$]\${[A-Z_][A-Z0-9_]*' | sed 's/.*{//' | sort -u)
example_vars=$(grep -E '^[A-Z_][A-Z0-9_]*=' "$HERE/.env.example" | cut -d= -f1 | sort -u)
[ -n "$compose_vars" ] || fail "found no variables in deploy/compose.yml"
[ "$compose_vars" = "$example_vars" ] || fail "deploy/.env.example does not match the compose files:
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
# The image's third-party notices (R-3.8.19), read from the same container (no shell in the image).
docker cp "$cid:/usr/share/doc/allmend-server/THIRD-PARTY-NOTICES.txt" "$TMP/notices.txt" >/dev/null 2>&1 || true
docker rm -f "$cid" >/dev/null
[ "$rc" = 0 ] || fail "deploy/allmend-server.toml: allmend-server migrate exited $rc: $(cat "$TMP/example.log")"

# --- the image carries the third-party notices ------------------------------------------------
# The server's crates and the web app's npm packages, each listed (`- name version (licence)`).
step "check the image's THIRD-PARTY-NOTICES.txt"
[ -s "$TMP/notices.txt" ] || fail "the image has no /usr/share/doc/allmend-server/THIRD-PARTY-NOTICES.txt"
grep -q '^- tokio [^ ]* (' "$TMP/notices.txt" || fail "THIRD-PARTY-NOTICES.txt does not list the server's crates (tokio)"
grep -q '^- react [^ ]* (' "$TMP/notices.txt" || fail "THIRD-PARTY-NOTICES.txt does not list the web app's npm packages (react)"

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

printf '# Inbox\n\n- [ ] smoke test the deployment @assign(agent:smoke-scout) @id(t-smk1)\n' > "$TMP/note.md"
HASH=$(sha256sum "$TMP/note.md" | cut -d' ' -f1)
curl -sS -m 20 -o "$TMP/body" -w '%{http_code}' -X PUT -H "Authorization: Bearer $TOKEN_A" \
  -H 'Content-Type: application/octet-stream' --data-binary "@$TMP/note.md" "$BASE/vaults/$VAULT/blobs/$HASH" > "$TMP/code"
expect 204 "upload blob"
# The vault's settings, as `allmend init` writes them: with them it is a vault the server's own
# copy opens (an agent's MCP session below), not only files.
printf 'name = "Smoke"\ntimezone = "UTC"\ninbox = "Inbox.md"\n' > "$TMP/config.toml"
CONFIG_HASH=$(sha256sum "$TMP/config.toml" | cut -d' ' -f1)
curl -sS -m 20 -o "$TMP/body" -w '%{http_code}' -X PUT -H "Authorization: Bearer $TOKEN_A" \
  -H 'Content-Type: application/octet-stream' --data-binary "@$TMP/config.toml" "$BASE/vaults/$VAULT/blobs/$CONFIG_HASH" > "$TMP/code"
expect 204 "upload the config's blob"
REV=$(api POST "/vaults/$VAULT/changes" "$TOKEN_A" \
  "{\"ops\":[{\"op\":\"put\",\"path\":\"Inbox.md\",\"hash\":\"$HASH\",\"base_hash\":null},{\"op\":\"put\",\"path\":\".allmend/config.toml\",\"hash\":\"$CONFIG_HASH\",\"base_hash\":null}],\"client_change_id\":\"smoke-1\"}" \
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

# --- the web app, served at / from the image (R-3.8.19) -------------------------------------
# get PATH OUT: a GET without a token; the body in OUT, the headers in $TMP/headers.
get() { curl -sS -m 20 -D "$TMP/headers" -o "$2" -w '%{http_code}' "$BASE$1" > "$TMP/code"; }
# header NAME: the value of response header NAME (case-insensitive), without the line's CR.
header() { grep -i "^$1:" "$TMP/headers" | sed -n 1p | cut -d: -f2- | tr -d '\r' | sed 's/^ *//'; }
get / "$TMP/index.html"
expect 200 "the web app at /"
grep -q '<div id="root">' "$TMP/index.html" || fail "/ is not the web app's index.html"
[ "$(header x-frame-options)" = DENY ] || fail "the web app is served without X-Frame-Options: DENY"
ENTRY=$(grep -o 'src="/assets/index-[A-Za-z0-9_-]*\.js"' "$TMP/index.html" | sed -n 1p | cut -d'"' -f2)
[ -n "$ENTRY" ] || fail "index.html names no entry script"
get "$ENTRY" "$TMP/entry.js"
expect 200 "the web app's entry script"
case "$(header content-type)" in *javascript*) ;; *) fail "$ENTRY served as $(header content-type)";; esac
# The web core: the module the entry script loads, and the WebAssembly it loads, served so a
# browser compiles it as it streams (application/wasm).
CORE=$(grep -o 'vault_wasm-[A-Za-z0-9_-]*\.js' "$TMP/entry.js" | sed -n 1p)
[ -n "$CORE" ] || fail "the entry script loads no web core"
get "/assets/$CORE" "$TMP/core.js"
expect 200 "the web core's module"
WASM=$(grep -o 'vault_wasm_bg-[A-Za-z0-9_-]*\.wasm' "$TMP/core.js" | sed -n 1p)
[ -n "$WASM" ] || fail "the web core's module loads no WebAssembly"
get "/assets/$WASM" "$TMP/core.wasm"
expect 200 "the web core's WebAssembly"
[ "$(header content-type)" = application/wasm ] || fail "$WASM served as $(header content-type)"
step "the web app is served at / (entry $ENTRY, core $WASM)"

# --- a cookie sign-in and one sync round with it (R-3.8.17) --------------------------------
# web METHOD PATH [BODY [TYPE]]: a request as the web app makes it, signed in by the session
# cookie and with its client header (X-Allmend-Client: web); the HTTP status is `code`.
web() {
  local method=$1 path=$2 body=${3:-} type=${4:-application/json}
  local args=(-sS -m 20 -D "$TMP/headers" -o "$TMP/body" -w '%{http_code}' -X "$method" "$BASE$path"
              -H "Cookie: allmend_session=$SESSION" -H 'X-Allmend-Client: web')
  [ -z "$body" ] || args+=(-H "Content-Type: $type" --data-binary "$body")
  curl "${args[@]}" > "$TMP/code"
  cat "$TMP/body"
}
curl -sS -m 20 -D "$TMP/headers" -o "$TMP/body" -w '%{http_code}' -X POST "$BASE/auth/login" -H 'Content-Type: application/json' \
  --data-binary "{\"email\":\"$EMAIL\",\"password\":\"$PASSWORD\",\"device_name\":\"browser\",\"session\":\"cookie\"}" > "$TMP/code"
expect 200 "cookie login (browser)"
SESSION=$(header set-cookie | grep -o '^allmend_session=[^;]*' | cut -d= -f2-)
[ -n "$SESSION" ] || fail "a cookie login set no allmend_session cookie"
case "$(header set-cookie)" in *HttpOnly*Secure*SameSite=Strict*) ;; *) fail "the session cookie lacks HttpOnly, Secure or SameSite=Strict: $(header set-cookie)";; esac
grep -q '"token"' "$TMP/body" && fail "a cookie login put the token in its body"
web GET /me | grep "\"$EMAIL\"" >/dev/null || fail "the session cookie does not sign in: $(cat "$TMP/body")"
expect 200 "GET /me by cookie"
# Without the client header, a change the cookie signs in is refused before anything happens.
curl -sS -m 20 -o "$TMP/body" -w '%{http_code}' -X POST "$BASE/vaults/$VAULT/changes" -H "Cookie: allmend_session=$SESSION" \
  -H 'Content-Type: application/json' --data-binary '{"ops":[]}' > "$TMP/code"
expect 403 "a change by cookie without X-Allmend-Client"
grep -q client_header_required "$TMP/body" || fail "refused without naming the client header: $(cat "$TMP/body")"
step "signed in by cookie (a change without the client header refused)"

printf '# From the browser\n\nWritten in the web app.\n' > "$TMP/web.md"
WEB_HASH=$(sha256sum "$TMP/web.md" | cut -d' ' -f1)
web PUT "/vaults/$VAULT/blobs/$WEB_HASH" "@$TMP/web.md" application/octet-stream >/dev/null
expect 204 "upload blob by cookie"
WEB_REV=$(web POST "/vaults/$VAULT/changes" \
  "{\"ops\":[{\"op\":\"put\",\"path\":\"From the browser.md\",\"hash\":\"$WEB_HASH\",\"base_hash\":null}],\"client_change_id\":\"smoke-web-1\"}" \
  | grep -o '"rev":[0-9]*' | cut -d: -f2)
expect 201 "push change by cookie"; [ "$WEB_REV" = "2" ] || fail "expected rev 2, got $WEB_REV"
web GET "/vaults/$VAULT/changes?since=$REV" | grep "$WEB_HASH" >/dev/null || fail "the cookie's pull lacks its change"
expect 200 "pull by cookie"
api GET "/vaults/$VAULT/changes?since=$REV" "$TOKEN_A" | grep "$WEB_HASH" >/dev/null || fail "the laptop does not see the browser's change"
step "one sync round by cookie: pushed rev $WEB_REV, pulled back, and the laptop sees it"
web POST /auth/logout >/dev/null
expect 204 "logout by cookie"
web GET /me >/dev/null
expect 401 "the cookie after logout"
step "logged out: the cookie no longer signs in"

# --- an agent on the server, through /mcp (R-3.13.1, R-3.13.2) -----------------------------
SCOUT=$(api POST /agent-tokens "$TOKEN_A" "{\"name\":\"smoke-scout\",\"role\":\"editor\",\"vault_ids\":[\"$VAULT\"]}" | field token)
expect 201 "create the agent's token"
MCP_SESSION=""
# mcp BODY: one JSON-RPC message to /mcp as the agent, in its session once it has one; the
# answer (JSON, or an event stream's data) on stdout, its headers in $TMP/headers. Its Host is
# the public URL's, as a reverse proxy passes it on: /mcp refuses any other (DNS rebinding).
PUBLIC_HOST=${ALLMEND_SERVER_PUBLIC_URL#*://}; PUBLIC_HOST=${PUBLIC_HOST%%/*}
mcp() {
  local args=(-sS -m 30 -D "$TMP/headers" -o "$TMP/body" -w '%{http_code}' -X POST "$BASE/mcp" -H "Host: $PUBLIC_HOST"
              -H "Authorization: Bearer $SCOUT" -H 'Content-Type: application/json'
              -H 'Accept: application/json, text/event-stream' --data-binary "$1")
  [ -z "$MCP_SESSION" ] || args+=(-H "Mcp-Session-Id: $MCP_SESSION")
  curl "${args[@]}" > "$TMP/code"
  case "$(code)" in 2??) ;; *) fail "MCP $1: HTTP $(code): $(cat "$TMP/body")";; esac
  cat "$TMP/body"
}
mcp '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"smoke","version":"1"}}}' > "$TMP/init"
grep '"serverInfo"' "$TMP/init" >/dev/null || fail "MCP initialize: $(cat "$TMP/init")"
MCP_SESSION=$(header mcp-session-id)
[ -n "$MCP_SESSION" ] || fail "MCP initialize gave no session"
mcp '{"jsonrpc":"2.0","method":"notifications/initialized"}' >/dev/null
# tool NAME ARGS: calls a tool; fails the smoke when the call is an error.
tool() {
  local answer
  answer=$(mcp "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$2}}")
  case "$answer" in *'"result"'*) ;; *) fail "MCP $1: $answer";; esac
  case "$answer" in *'"isError":true'*) fail "MCP $1 failed: $answer";; esac
}
tool claim_task '{"id":"t-smk1"}'
tool complete_task '{"id":"t-smk1"}'
# The agent's change reached the vault as the agent's (R-3.9.8): the laptop pulls it.
api GET "/vaults/$VAULT/changes?since=$WEB_REV" "$TOKEN_A" > "$TMP/changes"
expect 200 "pull the agent's change"
grep -q 'agent:smoke-scout' "$TMP/changes" || fail "no change by agent:smoke-scout: $(cat "$TMP/changes")"
# The last put of Inbox.md: its op object, then its own "hash" (not "base_hash").
DONE_HASH=$(grep -o '{[^{}]*"path":"Inbox.md"[^{}]*}' "$TMP/changes" | grep -o '"hash":"[0-9a-f]\{64\}"' | tail -n 1 | cut -d'"' -f4 || true)
[ -n "$DONE_HASH" ] || fail "the agent's change has no Inbox.md: $(cat "$TMP/changes")"
api GET "/vaults/$VAULT/blobs/$DONE_HASH" "$TOKEN_A" > "$TMP/done.md"
expect 200 "fetch the agent's Inbox.md"
grep -q '^- \[x\] smoke test the deployment' "$TMP/done.md" || fail "the task is not done in the agent's Inbox.md: $(cat "$TMP/done.md")"
step "an agent on the server completed t-smk1 through /mcp, and the laptop pulls it done"

REPORT=$(compose exec -T allmend-server /usr/local/bin/allmend-server verify "$VAULT" 2>/dev/null) || fail "allmend-server verify: $REPORT"
step "allmend-server verify: $REPORT"

# --- a vault moved with its history: export, then import (R-3.8.24) ---------------------------
# The archive any server takes; here it comes back to this one, as a vault moved away and back.
curl -sS -m 30 -o "$TMP/history.jsonl" -w '%{http_code}' -H "Authorization: Bearer $TOKEN_A" "$BASE/vaults/$VAULT/export" > "$TMP/code"
expect 200 "export the vault with its history"
grep -q '^{"kind":"header"' "$TMP/history.jsonl" || fail "the export does not start with its header: $(head -c 300 "$TMP/history.jsonl")"
curl -sS -m 60 -o "$TMP/body" -w '%{http_code}' -X POST -H "Authorization: Bearer $TOKEN_A" -H 'Content-Type: application/x-ndjson' \
  --data-binary "@$TMP/history.jsonl" "$BASE/vaults/import?name=Moved" > "$TMP/code"
expect 201 "import the archive as a new vault"
MOVED=$(field id < "$TMP/body")
[ -n "$MOVED" ] && [ "$MOVED" != "$VAULT" ] || fail "the import made no new vault: $(cat "$TMP/body")"
grep -q '"squashed":0' "$TMP/body" || fail "the import folded history it had every version of: $(cat "$TMP/body")"
# Every change as it was (the same account imports it, so every actor stays), and the same files.
api GET "/vaults/$VAULT/changes?since=0&limit=1000" "$TOKEN_A" > "$TMP/history.before"
api GET "/vaults/$MOVED/changes?since=0&limit=1000" "$TOKEN_A" > "$TMP/history.after"
cmp -s "$TMP/history.before" "$TMP/history.after" || fail "the moved vault's history differs: $(cat "$TMP/history.after")"
api GET "/vaults/$VAULT/manifest" "$TOKEN_A" > "$TMP/files.before"
api GET "/vaults/$MOVED/manifest" "$TOKEN_A" > "$TMP/files.after"
cmp -s "$TMP/files.before" "$TMP/files.after" || fail "the moved vault's files differ: $(cat "$TMP/files.after")"
REPORT=$(compose exec -T allmend-server /usr/local/bin/allmend-server verify "$MOVED" 2>/dev/null) || fail "allmend-server verify (moved): $REPORT"
step "moved the vault with its history: $(grep -c '"kind":"change"' "$TMP/history.jsonl") changes, the same files, verify: $REPORT"

# E9: the happy path logs no errors.
if compose logs --no-color allmend-server 2>&1 | grep '"level":"ERROR"' >/dev/null; then fail "allmend-server logged an error"; fi
step "no error-level log lines"

step "SMOKE PASSED"
