# Spike: file locks and change events across sandbox mounts

Date: 2026-11-30. Step 7 of docs/proposals/agents-in-the-app.md (bring your own sandbox; decision
2026-11-29-sandboxed-agents-mean-bring-your-own-sandbox-no-generated-sa). Run by an agent in a
Linux container with rootless Podman behind the Docker CLI; macOS and Windows researched, not run.

**What came of it** (built on 2026-11-30):

- Recommendation 3, the lock that holds across VM mounts, was built at the owner's word ("Build
  the lock that works across vm mounts. We don't want data loss."): decision
  2026-11-30-writers-also-take-a-lock-directory-with-a-lease-so-the-write (R-3.3.7). Experiment F
  run again with it lost nothing. So "close the vault in the app while the agent writes" below is
  no longer advice.
- Recommendations 1, 2, 4, 5 and 6: "Check connection" and `allmend check` (R-3.3.93, R-3.6.88;
  decision 2026-11-30-check-connection-for-a-sandbox-is-a-handshake-through-two-fi), "Check for
  changes by other programs" with the history-log tail and a metadata scan (R-3.6.87; decision
  2026-11-30-the-app-also-checks-for-changes-on-a-timer), `mount` in presence (R-3.3.83), the uid
  error (R-3.3.94) and the help in the Connect dialog (R-3.6.88).
- Q-7.1 (block or warn) became moot with the lock and is taken as "warn"; Q-7.2 (check offered,
  not required) and Q-7.3 (name synchronized file shares as unsupported) were taken as
  recommended; all three are marked assumed in the spec.

The findings as the spike reported them (file and line references are to commit c253608):

**In short:** on a Linux host with native Docker or Podman, locks, change events and claims all hold across the mount (tested). On Docker Desktop (macOS, Windows, and Linux too, since it runs a VM) the kernel sources say the app's lock and the container's lock most likely do not exclude each other. In my simulation of that case, one task out of 80 was silently lost while the CLI reported success.

## 1. What Allmend relies on across processes

1. **Write lock.** `.allmend/local/write.lock` is opened read-write and locked with `File::lock()`, which is `flock(LOCK_EX)` on Linux and macOS and `LockFileEx` on Windows. Every write and its history record run inside it.
   - `crates/vault-core/src/vault/fs/native.rs:28` and `:593-612` (`with_lock`)
   - `crates/vault-core/src/vault/mod.rs:617` (`locked`); spec R-3.3.7 at `docs/SPEC.md:960`
2. **Compare-and-swap under that lock.** Each write re-reads the file and refuses with a conflict if the hash changed.
   - `vault/mod.rs:650-673` (`write`), `:822-846` (`retrying`; claims never re-apply), `:927`, `:963`, `:1028`
   - claims: `ops/claim.rs:337`, `session/claims.rs:518`
3. **Atomic exchange.** `renameat2(RENAME_EXCHANGE)` swaps the new file in and puts back anything another program wrote meanwhile; `RENAME_NOREPLACE` covers creating a file. If the call fails with `EINVAL`, `ENOSYS` or `EOPNOTSUPP`, it falls back to a hard link, then to check-then-rename, which has a short window. Windows always uses the fallback.
   - `native.rs:139-166`, `:296-353`, `:816-835`
4. **File writes.** A temp file is written, flushed, renamed over the target, and the folder is flushed (`native.rs:110`, `:168`, `:677`).
5. **History log.** One `O_APPEND` write plus `sync_data` per record, under the lock (`history/mod.rs:704`, `native.rs:688-699`).
6. **The app's view of other processes' writes.** The `notify` watcher (inotify, FSEvents, ReadDirectoryChangesW) is recursive with a 150 ms debounce, and rescans after an overflow (`vault/watch.rs:83-110`, `:136-205`). The app starts one per vault and passes changes on through `take_in` / `changed_files` (`app/src-tauri/src/core.rs:413`, `:780`). **There is no polling fallback:** if no event arrives, the app never re-reads the file.
7. **Presence.** `.allmend/local/agents/*.json`, read on demand rather than through events (`vault/presence.rs`).

## 2. Linux, native engine (tested)

The engine here is rootless Podman 6.2.1 behind the Docker CLI. My session itself runs in a container, so the "host" and "sandbox" sides were sibling containers bind-mounting one host btrfs folder. Locks and inotify work on the file, not the mount namespace, so this matches a host process. The binary was a copy of the glibc sidecar `allmend 0.1.0`, run in `debian:bookworm-slim`.

| Experiment | Result |
|---|---|
| A. Sandbox writes, host watches | Raw inotify saw every write, including the exchange. `allmend watch` recorded the sandbox's direct edits as `external` and stayed silent on CLI writes, as designed. |
| B. Lock across the mount | While one side held `flock`, the other side's `allmend add` waited 3.9 s, and `flock -n` was refused. |
| C. Race, normal: both sides add 40 tasks each, then claim the same 20 tasks | All 80 adds kept. Each of the 20 claims had exactly one winner (13 and 7); losers got exit 7 "held by agent:… since …". No duplicate ids, all 126 history lines valid JSON. |
| D. Sandbox runs as a different uid | `error: lock 'write.lock': Permission denied (os error 13)`, exit 3. Nothing was written, so it fails safely, but the user has to fix it. |
| E. Locks made a no-op on one side (an `LD_PRELOAD` shim) | No content lost, because the exchange put it back. But history gained 25 extra `external` records, which muddles who did what. |
| F. Locks no-op **and** `renameat2` returning `EINVAL` on both sides (the 9P case) | **One add (`add-sandbox-0`) was silently lost from `Inbox.md`.** The CLI printed success, no conflict callout was written, and its version survives only in a history blob. Claims still had one winner each, but the same window applies to them, so that is luck. |

## 3. macOS and Windows (researched, not tested)

- **Docker Desktop shares files through a VM on all three systems**, including Linux (https://docs.docker.com/desktop/setup/install/linux/).
  - macOS uses VirtioFS by default, or gRPC FUSE (https://docs.docker.com/desktop/settings-and-maintenance/settings/).
  - Windows with WSL 2 uses 9P (https://www.docker.com/blog/file-sharing-with-docker-desktop/).
  - Synchronized file shares copy files both ways into the VM and can show "Conflict" (https://docs.docker.com/desktop/features/synchronized-file-sharing/). Locks can't cross a sync, so a vault must never be on one.
  - None of these Docker pages say anything about locking.
- **Locks on FUSE (VirtioFS, gRPC FUSE) stay inside the VM** unless the file server opts in. In the Linux kernel, `fuse_file_flock` takes a VM-local lock when `no_flock` is set, and `no_flock` is set unless the server offers `FUSE_FLOCK_LOCKS` (`fs/fuse/file.c` and `fs/fuse/inode.c` at git.kernel.org).
  - Upstream virtiofsd needed special flags to forward locks (https://listman.redhat.com/archives/virtio-fs/2021-December/004537.html, https://bugzilla.redhat.com/show_bug.cgi?id=2055537).
  - Whether Apple's or Docker's own server forwards them is not documented (verify).
  - Field evidence: the SQLite team says SQLite on a Docker Desktop for Mac bind mount can't work, because host and VM are separate kernels (https://sqlite.org/forum/forumpost/29b17a0cffd36428).
- **Locks on 9P are only as good as the server.** The kernel sends `flock` to the server (`fs/9p/vfs_file.c`).
  - QEMU's 9P server answers success without locking anything; its source says "that too ignored currently" (`hw/9pfs/9p.c`, https://gitlab.com/qemu-project/qemu/-/raw/master/hw/9pfs/9p.c). That is experiment F exactly.
  - Microsoft's Plan 9 server for WSL 2 is undocumented (verify; probably not shared with the app's `LockFileEx`).
- **No exchange on 9P.** `v9fs_vfs_rename` returns `EINVAL` for any rename flag, so Allmend falls back to check-then-rename. FUSE falls back the same way when the server lacks `RENAME2`.
- **Change events in the direction we need** (container writes, host app watches) very likely arrive. The host-side file server makes real APFS or NTFS writes, which fire FSEvents and ReadDirectoryChangesW (verify on a real machine).
- **The other direction is documented as broken on Windows.** Docker: "Linux containers only receive file change events, 'inotify events', if the original files are stored in the Linux filesystem" (https://docs.docker.com/desktop/features/wsl/best-practices/). WSL issue #4739 is still open (https://github.com/microsoft/WSL/issues/4739). One comment there claims even Linux-side writes on `/mnt/c` fire no inotify with the default mount options (verify). If true, an `allmend watch` inside a sandbox on Windows would miss the agent's own direct edits.

## 4. Other sandboxes

- **bubblewrap and firejail:** same kernel, so locks and events hold, as long as nothing overlays the vault. `--overlay`, `--tmpfs` or `--private` copies would send writes elsewhere.
- **The agents' built-in sandboxes** (Seatbelt on macOS, Landlock/seccomp on Linux): same kernel and file system, so they hold. These are the safest option for a vault.
- **devcontainers:** whatever applies to Docker on that host OS. "Clone into a container volume" and Codespaces don't use the user's vault at all.
- **VMs with a shared folder:**
  - QEMU 9p: locks do nothing (source above) and there is no exchange.
  - virtiofs: locks stay inside the VM unless the daemon forwards them.
  - VirtualBox, VMware, Parallels and Lima's sshfs: assume locks don't cross and events are unreliable (verify).
- **gVisor:** assume locks stay inside the sandbox and outside changes aren't evented (verify).

## 5. Recommendations

1. **"Check connection" as a probe through the vault**, under `.allmend/local/probe/`, which is never synced or watched.
   - The app writes `<code>.json`, takes `write.lock` and holds it.
   - In the sandbox, the user runs `allmend check --vault /vault --code K7Q2`, or the agent calls an MCP tool `check_connection`. It:
     - reads the probe file, which proves it is the same vault;
     - tries `flock(LOCK_NB)`: being granted means locks don't cross;
     - checks it can open `write.lock` for writing, which catches a uid mismatch;
     - tests the exchange on two temp files;
     - records the file system type from `statfs` (FUSE `0x65735546`, 9P `0x01021997`);
     - creates and removes a temp file in the vault root so the app's watcher sees an event;
     - writes a reply file.
   - The app checks it saw that event within 2 s and reads the reply. It then checks the reverse direction: the sandbox holds the lock for 3 s and the app's `try_lock` must be refused.
   - The result is four ✓/✗ lines, each ✗ linking to its fix: same vault, the agent's writes reach the app, locks shared, files owned by you. About 2 h. On Linux CI the no-op `flock` shim reproduces a failed check.
2. **A fallback that doesn't need events (cheap):** the app tails `history/log.jsonl` every 2 s using the existing `Fs::read_from`, and runs `take_in` on the paths it names. That covers missed events, WSL 9P and synchronized shares, including agent edits that an in-sandbox `allmend watch` recorded. It should be recorded as a technical decision extending 2026-11-30-the-watcher-reports-what-changed-on-disk.
3. **A lock that works over a VM mount, only if the real-machine probe fails** (which I expect). Every writer would take `flock` plus a lock directory made with `mkdir`, which the file server makes atomic. It would carry an owner and a lease of about 10 s, be broken by an atomic rename when stale, and be re-checked by the writer before its final swap. This is option (ii) of proposal §3.4.4. Option (i), pausing the app's writes while a sandboxed writer is live, is simpler but stalls the Agents view while an agent works.
4. **Note the mount type in presence.** `allmend mcp` adds `mount: local | virtiofs | 9p` to its presence file, so the agent's card can warn even if the user never ran the check.
5. **A clearer uid error:** say the vault's files belong to another user, and to run the container as your own user (`--user "$(id -u):$(id -g)"`; rootless Podman `--userns=keep-id`).
6. **Help page:**
   - Linux with Docker Engine, Podman, bubblewrap or firejail: supported; run as your own uid and put no overlay over the vault.
   - Docker Desktop and VMs: use a plain bind mount; never synchronized file shares or named volumes; on Windows keep the vault on the Windows disk the app uses. Run Check connection; if "locks shared" fails, close the vault in the app while the agent writes, until recommendation 3 ships.
   - Remote sandboxes: the vault isn't shared there; use sync once the app has it.

**Questions for the product owner:**
- **Q-7.1** When the check shows locks aren't shared, should the app block the connection or warn? I recommend warn, with a persistent badge on the agent's card until the cross-mount lock ships. Blocking would make Docker Desktop on Mac and Windows unusable for sandboxes.
- **Q-7.2** Must the check pass before a sandboxed agent counts as connected? I recommend no: offer it at the end of "Use in your sandbox" and show "not checked" on the card.
- **Q-7.3** Should the help page name synchronized file shares as unsupported? I recommend yes.

**Still to verify on real machines:**
- macOS with VirtioFS and with gRPC FUSE: locks, exchange, and host change events for container writes.
- Windows with WSL 2 and the vault on `C:\`: locks, ReadDirectoryChangesW for container writes, and inotify inside the container for its own writes.
- `scenario.sh`, adapted to run `allmend` on the host side, reproduces experiments C, E and F in about a minute on those machines.

## Appendix: the scripts

Kept here so the experiments can be run again (on macOS and Windows hosts especially). The
binary used (`allmend 0.1.0`, the glibc sidecar), the `noflock.so` built from `noflock.c`, the
logs and the downloaded kernel, QEMU and virtiofsd sources stayed on the spike's machine and are
not in the repository. `scenario.sh` expects Docker volumes `spike7-bin` (the binary, the shim and
these scripts at `/b`) and `spike7-vault`; experiment E adds `-e LD_PRELOAD=/b/noflock.so` to one
side, experiment F to both, plus `--security-opt seccomp=seccomp-norename2.json`.

### `setup.sh`

A fresh vault with 20 race tasks.

```sh
#!/bin/sh
# Usage: setup.sh <vault>: a fresh vault with 20 race tasks, both agents in claim mode `unassigned`.
V=$1; A="/b/allmend --vault $V"
rm -rf $V $V.ids; mkdir -p $V; $A init $V >/dev/null 2>&1 || /b/allmend init $V >/dev/null
printf '\n[agents.hostside]\nclaim = "unassigned"\n\n[agents.sandbox]\nclaim = "unassigned"\n' >> $V/.allmend/config.toml
i=0; while [ $i -lt 20 ]; do $A add "race-$i" >/dev/null; i=$((i+1)); done
grep -o "@id(t-[a-z0-9]*)" $V/Inbox.md | sed 's/@id(\(.*\))/\1/' > $V.ids
echo "setup $V: $(wc -l < $V.ids) race tasks"
```

### `race.sh`

One side of a race: adds, then claims every race task.

```sh
#!/bin/sh
# Usage: race.sh <vault> <side> <n_adds> <start_epoch>
# Waits until start_epoch, adds n tasks, then tries to claim every task in <vault>/../ids-<name>.
V=$1; side=$2; n=$3; start=$4
A="/b/allmend --vault $V"
while [ "$(date +%s)" -lt "$start" ]; do :; done
i=0; while [ $i -lt $n ]; do $A add "add-$side-$i" >/dev/null 2>/tmp/err || echo "ADDFAIL $side $i $(tail -1 /tmp/err)"; i=$((i+1)); done
for id in $(cat $V.ids); do
  out=$($A claim $id --as agent:$side 2>&1); rc=$?
  echo "CLAIM $side $id rc=$rc $(echo $out | head -c 160)"
done
```

### `scenario.sh`

Both sides at once in two containers, then the counts.

```sh
#!/bin/sh
# Usage: scenario.sh <name> "<host-side docker opts>" "<sandbox-side docker opts>"  (run on the docker client)
name=$1; hopts=$2; sopts=$3; V=/vault/$name; N=40
docker run --rm -v spike7-bin:/b:ro -v spike7-vault:/vault debian:bookworm-slim /b/setup.sh $V
T=$(( $(date +%s) + 4 ))
docker run -d --name spike7-$name-h $hopts -v spike7-bin:/b:ro -v spike7-vault:/vault debian:bookworm-slim /b/race.sh $V hostside $N $T >/dev/null
docker run -d --name spike7-$name-s $sopts -v spike7-bin:/b:ro -v spike7-vault:/vault debian:bookworm-slim /b/race.sh $V sandbox $N $T >/dev/null
docker wait spike7-$name-h spike7-$name-s >/dev/null
docker logs spike7-$name-h > logs-$name.txt 2>&1; docker logs spike7-$name-s >> logs-$name.txt 2>&1
docker rm spike7-$name-h spike7-$name-s >/dev/null
echo "claims won: $(grep -c 'rc=0' logs-$name.txt) of 20; add failures: $(grep -c ADDFAIL logs-$name.txt); other claim errors: $(grep CLAIM logs-$name.txt | grep -vc 'rc=0\|rc=7')"
docker run --rm -v spike7-bin:/b:ro -v spike7-vault:/vault python:3.13-alpine python -I /b/verify.py $V $N
```

### `verify.py`

What survived a race.

```python
# Usage: verify.py <vault> <n_adds_per_side>: counts what survived a race.
import json, re, sys, glob, collections
v, n = sys.argv[1], int(sys.argv[2])
text = "".join(open(p).read() for p in glob.glob(v + "/**/*.md", recursive=True) if "/views/" not in p and "AGENTS.md" not in p)
adds = {s: len(set(re.findall(r"add-%s-(\d+)" % s, text))) for s in ("hostside", "sandbox")}
race = [l for l in text.splitlines() if re.search(r"\brace-\d+\b", l)]
assigned = collections.Counter(tuple(sorted(re.findall(r"agent:(\w+)", l))) for l in race)
ids = re.findall(r"@id\((t-[a-z0-9]+)\)", text)
bad = 0; lines = 0
for l in open(v + "/.allmend/local/history/log.jsonl"):
    lines += 1
    try: json.loads(l)
    except Exception: bad += 1
print(json.dumps({"vault": v, "adds_expected_each": n, "adds_present": adds, "race_tasks": len(race),
  "race_assignment": {"+".join(k) or "none": c for k, c in assigned.items()},
  "duplicate_ids": len(ids) - len(set(ids)), "conflict_callouts": text.lower().count("conflict"),
  "history_lines": lines, "history_bad_lines": bad}))
```

### `hist.py`

What history says about it.

```python
# Usage: hist.py <vault>: what the history log says about the race (records per op/actor, missing adds).
import json, re, sys, collections
v = sys.argv[1]
recs = [json.loads(l) for l in open(v + "/.allmend/local/history/log.jsonl")]
print("keys:", sorted(recs[-1].keys()))
c = collections.Counter((r.get("op"), str(r.get("actor")), bool(r.get("claim"))) for r in recs)
for k, n in sorted(c.items(), key=str): print(n, k)
text = open(v + "/Inbox.md").read()
for side in ("hostside", "sandbox"):
    missing = [i for i in range(40) if not re.search(r"add-%s-%d\b" % (side, i), text)]
    print(side, "missing in file:", missing)
```

### `inotify_watch.py`

A raw recursive inotify logger.

```python
# Minimal recursive inotify watcher (ctypes, no deps): prints one line per event with a timestamp.
import ctypes, os, struct, sys, time
libc = ctypes.CDLL(None, use_errno=True)
IN_ALL = 0x00000002|0x00000008|0x00000040|0x00000080|0x00000100|0x00000200|0x00000004  # MODIFY CLOSE_WRITE MOVED_FROM MOVED_TO CREATE DELETE ATTRIB
NAMES = {0x2:"MODIFY",0x4:"ATTRIB",0x8:"CLOSE_WRITE",0x40:"MOVED_FROM",0x80:"MOVED_TO",0x100:"CREATE",0x200:"DELETE",0x4000:"Q_OVERFLOW",0x40000000:"ISDIR"}
root = sys.argv[1]
fd = libc.inotify_init()
wds = {}
def add(p):
    wd = libc.inotify_add_watch(fd, p.encode(), IN_ALL)
    if wd >= 0: wds[wd] = p
for d, _, _ in os.walk(root): add(d)
print("WATCHING", len(wds), "dirs", flush=True)
while True:
    buf = os.read(fd, 65536); i = 0
    while i < len(buf):
        wd, mask, cookie, ln = struct.unpack_from("iIII", buf, i)
        name = buf[i+16:i+16+ln].rstrip(b"\0").decode()
        i += 16 + ln
        path = os.path.join(wds.get(wd, "?"), name)
        if mask & 0x40000000 and mask & 0x100: add(path)
        kinds = "|".join(v for k, v in NAMES.items() if mask & k)
        print(f"{time.time():.3f} {kinds} {path}", flush=True)
```

### `noflock.c`

The shim that makes `flock` a no-op.

```c
/* Test shim: flock() succeeds without locking, as on a mount whose locks stay on one side. */
int flock(int fd, int op) { (void)fd; (void)op; return 0; }
```

### `seccomp-norename2.json`

The profile that makes `renameat2` fail with `EINVAL`.

```json
{"defaultAction":"SCMP_ACT_ALLOW","syscalls":[{"names":["renameat2"],"action":"SCMP_ACT_ERRNO","errnoRet":22}]}
```
