#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The self-host script's own test (`make self-host-test`, part of `make check`), with a fake
# `docker` and its own env file, so it touches neither deploy/.env nor a container:
# a first run writes the env file (mode 600, random keys, the port and this computer's address),
# builds the image and starts compose; a second run with another port keeps the keys and moves the
# address with the port; a public URL given is kept across later runs; bad arguments are refused
# before anything runs; a port another program holds is refused; a server never ready fails with
# its logs, bounded; stop stops; --data-dir keeps the data in a folder (compose.data-dir.yml on top,
# the server's subfolder handed to its user), kept on later runs, and refuses to move away from
# data already somewhere else, or onto a vault.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=deploy/bounded.sh
. "$here/bounded.sh"
dir=$(mktemp -d)
listener=""
trap '[ -z "$listener" ] || kill "$listener" 2>/dev/null; rm -rf "$dir"' EXIT
fail() { echo "self-host.test: $*" >&2; exit 1; }

mkdir -p "$dir/bin"
cat >"$dir/bin/docker" <<'FAKE'
#!/usr/bin/env bash
echo "docker $*" >>"$FAKE_CALLS"
case "$1" in
  build) cat >/dev/null ;;
  volume) case " ${FAKE_VOLUMES:-} " in *" $3 "*) ;; *) exit 1 ;; esac ;;
  compose)
    case "$*" in
      *" ps -q "*) ;;
      *" logs "*) echo "fake server log line" ;;
      *" exec -T allmend-server /usr/local/bin/allmend-server healthcheck --path /readyz") [ "$FAKE_READY" = yes ] ;;
    esac ;;
  *) exit 1 ;;
esac
FAKE
chmod +x "$dir/bin/docker"

env_file="$dir/env"
# run [args...]: the script's status and output, bounded at 30 s; the fakes' calls in $dir/calls.
run() {
  status=0
  : >"$dir/calls"
  out=$(bounded 30 env FAKE_CALLS="$dir/calls" FAKE_VOLUMES="${VOLUMES:-}" FAKE_READY="${READY:-yes}" SELF_HOST_ENV="$env_file" \
    SELF_HOST_WAIT_SECONDS=2 PATH="$dir/bin:$PATH" bash "$here/self-host.sh" "$@" 2>&1) || status=$?
  [ "$status" -ne 124 ] || fail "self-host hung on '$*': $out"
}
val() { sed -n "s/^$1=//p" "$env_file"; }
# A port nothing on this computer listens on, from the free range.
free_port() {
  p=$((40000 + $$ % 20000))
  while (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; do p=$((p + 1)); done
  echo "$p"
}

# A first run: the env file with fresh keys and the port, then build, compose up, ready.
port=$(free_port)
run --port "$port"
[ "$status" -eq 0 ] || fail "a first run failed: $out"
[ "$(val ALLMEND_SERVER_PORT)" = "$port" ] || fail "port not written: $(cat "$env_file")"
[ "$(val ALLMEND_SERVER_PUBLIC_URL)" = "http://localhost:$port" ] || fail "public URL not this computer's: $(cat "$env_file")"
key=$(val S3_ACCESS_KEY)
secret=$(val S3_SECRET_KEY)
[ "${#key}" -eq 32 ] && [ "${#secret}" -eq 64 ] || fail "keys not 16 and 32 random bytes: '$key' '$secret'"
[ "$(val ALLMEND_SERVER_SIGNUP)" = first-user ] || fail "sign-up not first-user by default"
[ "$(grep -c '^ALLMEND_SERVER_PORT=' "$env_file")" -eq 1 ] || fail "port written twice: $(cat "$env_file")"
case "$(ls -l "$env_file")" in -rw-------*) ;; *) fail "env file readable by others: $(ls -l "$env_file")" ;; esac
grep -q "^docker build -f deploy/allmend-server/Dockerfile -t allmend-server:local -$" "$dir/calls" || fail "image not built: $(cat "$dir/calls")"
grep -q "^docker compose -f .*deploy/compose.yml --env-file $env_file up -d$" "$dir/calls" || fail "compose not started with the env file: $(cat "$dir/calls")"
grep -q "^docker compose -f .*deploy/compose.yml --env-file $env_file exec -T allmend-server /usr/local/bin/allmend-server healthcheck --path /readyz$" "$dir/calls" || fail "readiness not asked of the server: $(cat "$dir/calls")"
echo "$out" | grep -q "Address:  http://localhost:$port" || fail "the address not printed: $out"

# Again with another port and sign-up, without building: the keys stay, the address follows.
port2=$(free_port)
[ "$port2" != "$port" ] || port2=$((port + 1))
run --port="$port2" --signup open --no-build
[ "$status" -eq 0 ] || fail "a second run failed: $out"
[ "$(val S3_ACCESS_KEY)" = "$key" ] && [ "$(val S3_SECRET_KEY)" = "$secret" ] || fail "keys changed on a second run"
[ "$(val ALLMEND_SERVER_PUBLIC_URL)" = "http://localhost:$port2" ] || fail "address did not follow the port: $(cat "$env_file")"
[ "$(val ALLMEND_SERVER_SIGNUP)" = open ] || fail "sign-up not set"
grep -q "^docker build" "$dir/calls" && fail "built despite --no-build"

# A public URL given is kept, also when a later run changes the port.
run --public-url https://vault.example.org --no-build
[ "$(val ALLMEND_SERVER_PUBLIC_URL)" = https://vault.example.org ] || fail "public URL not set"
run --port "$port" --no-build
[ "$(val ALLMEND_SERVER_PUBLIC_URL)" = https://vault.example.org ] || fail "a given public URL was replaced on a port change"

# Bad arguments: refused before docker runs.
for args in "--port 0" "--port 70000" "--port 80a" "--signup everyone" "--public-url vault.example.org" "--bogus" "--port"; do
  # shellcheck disable=SC2086 # each case is several words on purpose
  run $args
  [ "$status" -ne 0 ] || fail "'$args' was not refused"
  [ -s "$dir/calls" ] && fail "'$args' ran something: $(cat "$dir/calls")"
done

# A port another program holds: refused, naming it, before anything is built or started.
if command -v python3 >/dev/null 2>&1; then
  taken=$(free_port)
  python3 -c "import socket,time; s=socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(('127.0.0.1', $taken)); s.listen(); time.sleep(60)" &
  listener=$!
  for _ in $(seq 1 50); do (exec 3<>"/dev/tcp/127.0.0.1/$taken") 2>/dev/null && break; sleep 0.1; done
  run --port "$taken"
  [ "$status" -ne 0 ] || fail "a taken port was not refused"
  echo "$out" | grep -q "port $taken is taken" || fail "a taken port not named: $out"
  grep -q "up -d\|^docker build" "$dir/calls" && fail "built or started on a taken port: $(cat "$dir/calls")"
  kill "$listener" 2>/dev/null || true
  listener=""
fi

# A server never ready: fails after the wait with its log lines, not hanging.
READY=no run --port "$port" --no-build
[ "$status" -ne 0 ] || fail "a server never ready passed"
echo "$out" | grep -q "not ready after 2s" || fail "not-ready not reported: $out"
echo "$out" | grep -q "fake server log line" || fail "the server's logs not shown: $out"

# stop: compose stop with the env file.
run stop
[ "$status" -eq 0 ] || fail "stop failed: $out"
grep -q "^docker compose -f .*deploy/compose.yml --env-file $env_file stop$" "$dir/calls" || fail "stop did not stop: $(cat "$dir/calls")"

# --data-dir: a relative folder is stored as an absolute one, its subfolders made, the server's
# handed to uid 65532 in a container, and compose run with the override on top.
env_file="$dir/env-data"
cd "$dir"
run --port "$port" --no-build --data-dir "data/srv/"
cd - >/dev/null
[ "$status" -eq 0 ] || fail "a run with --data-dir failed: $out"
[ "$(val ALLMEND_DATA_DIR)" = "$dir/data/srv" ] || fail "data folder not stored absolute: $(cat "$env_file")"
[ -d "$dir/data/srv/seaweedfs" ] && [ -d "$dir/data/srv/server" ] || fail "the data subfolders not made"
override="-f .*deploy/compose.yml -f .*deploy/compose.data-dir.yml --env-file $env_file"
grep -q "^docker compose $override run --rm --no-deps -T --user 0 --entrypoint chown -v $dir/data/srv/server:/d:z seaweedfs 65532:65532 /d$" "$dir/calls" \
  || fail "the server's folder not handed to its user: $(cat "$dir/calls")"
grep -q "^docker compose $override up -d$" "$dir/calls" || fail "compose not started with the data folder: $(cat "$dir/calls")"
echo "$out" | grep -q "Data:     $dir/data/srv/server (accounts) and $dir/data/srv/seaweedfs (vaults)" || fail "the data folder not printed: $out"
# A later run without the option keeps the folder; so does stop.
run --no-build
grep -q "^docker compose $override up -d$" "$dir/calls" || fail "the data folder not kept: $(cat "$dir/calls")"
run stop
grep -q "^docker compose $override stop$" "$dir/calls" || fail "stop without the data folder: $(cat "$dir/calls")"
# Moving away from a folder that holds data: refused, the folder kept, nothing started.
run --no-build --data-dir "$dir/elsewhere"
[ "$status" -ne 0 ] || fail "a move away from data was allowed"
echo "$out" | grep -q "the data is in $dir/data/srv" || fail "the move's refusal does not name the data: $out"
[ "$(val ALLMEND_DATA_DIR)" = "$dir/data/srv" ] || fail "a refused move changed the env file"
grep -q "up -d" "$dir/calls" && fail "started after a refused move: $(cat "$dir/calls")"
# The same folder again is no move.
run --no-build --data-dir "$dir/data/srv"
[ "$status" -eq 0 ] || fail "the same data folder again was refused: $out"

# From volumes that exist to a folder: refused, naming the volume.
env_file="$dir/env-vol"
VOLUMES="allmend_seaweedfs-data" run --port "$port" --no-build --data-dir "$dir/fresh"
[ "$status" -ne 0 ] || fail "a data folder beside existing volumes was allowed"
echo "$out" | grep -q "in the volume allmend_seaweedfs-data" || fail "the volume not named: $out"
[ -z "$(val ALLMEND_DATA_DIR)" ] || fail "a refused data folder was stored"
grep -q "up -d" "$dir/calls" && fail "started beside existing volumes: $(cat "$dir/calls")"

# A vault folder, /, and paths compose can't carry: refused before anything runs.
mkdir -p "$dir/vault/.allmend"
for d in "$dir/vault" / "$dir/a:b" "$dir/a\$b"; do
  run --data-dir "$d"
  [ "$status" -ne 0 ] || fail "--data-dir '$d' was not refused"
  [ -s "$dir/calls" ] && fail "--data-dir '$d' ran something: $(cat "$dir/calls")"
done
echo "$out" | grep -q "must not contain" || fail "the bad path's refusal unclear: $out"

echo "self-host.test: ok"
