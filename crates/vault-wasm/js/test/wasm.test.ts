// SPDX-License-Identifier: AGPL-3.0-or-later
// The built WASM package in Node, over the memory adapter (R-3.12.1 to R-3.12.5). Needs
// `crates/vault-wasm/pkg/` (see crates/vault-wasm/README section in docs/SPEC.md 3.12: build with
// cargo and wasm-bindgen --target web). Real browsers (picked folder, OPFS) are a gap: no
// headless browser runs here yet.
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { beforeAll, describe, expect, it } from "vitest";
import { VaultClient } from "../src/client";
import { MemoryStorage, VAULT_DIR } from "../src/storage";
import { MemoryWal } from "../src/wal";

const pkg = fileURLToPath(new URL("../../pkg/", import.meta.url));
type Wasm = typeof import("../../pkg/vault_wasm.js");
type WebVault = import("../../pkg/vault_wasm.js").WebVault;
let wasm: Wasm;
let memory: WebAssembly.Memory;

beforeAll(async () => {
  if (!existsSync(`${pkg}vault_wasm_bg.wasm`)) {
    throw new Error(`build the package first: ${pkg} is missing (see docs/SPEC.md 3.12)`);
  }
  wasm = (await import("../../pkg/vault_wasm.js")) as Wasm;
  memory = wasm.initSync({ module: readFileSync(`${pkg}vault_wasm_bg.wasm`) }).memory;
});

const text = (b: Uint8Array | null | undefined) => (b ? new TextDecoder().decode(b) : null);

/** What `f` throws, or `undefined` when it returns. */
function thrown(f: () => unknown): unknown {
  try {
    f();
  } catch (e) {
    return e;
  }
  return undefined;
}

async function fresh(storage = new MemoryStorage()) {
  const vault = (await wasm.openVault("v1", storage, { init: { name: "Web", timezone: "UTC" } })) as WebVault;
  return { vault, storage, client: new VaultClient(vault) };
}

describe("vault-wasm in Node", () => {
  it("creates a vault in the storage and opens it again (R-3.12.1)", async () => {
    const { vault, storage } = await fresh();
    // R-3.3.100: `VaultSummary.history_days` carries the retention, 30 by default.
    expect(vault.summary()).toEqual({ id: "v1", name: "Web", location: { kind: "browser" }, week_start: "monday", statuses: ["In progress", "Blocked", "Waiting"], history_days: 30, templates: "templates" });
    expect(vault.hasPending()).toBe(true);
    const report = await vault.flush();
    expect(report.conflicts).toEqual([]);
    expect(storage.files.has(".allmend/config.toml")).toBe(true);
    expect(storage.files.has(".allmend/local/history/log.jsonl")).toBe(true);
    const again = (await wasm.openVault("v1", storage, undefined)) as WebVault;
    expect(again.listNotes()).toEqual(vault.listNotes());
    // R-3.6.54: the first notes only, in the same order.
    const every = vault.listNotes() as unknown[];
    expect(every.length).toBeGreaterThan(1);
    expect(vault.listNotes(1)).toEqual(every.slice(0, 1));
    await expect(wasm.openVault("v2", new MemoryStorage(), null)).rejects.toMatchObject({ code: "notFound" });
  });

  it("creates a vault with the statuses the app passes in its language (R-3.1.65)", async () => {
    const storage = new MemoryStorage();
    const statuses = ["En cours", "Bloquée", "En attente"];
    const vault = (await wasm.openVault("v2", storage, { init: { name: "Web", timezone: "UTC", statuses } })) as WebVault;
    expect((vault.summary() as { statuses: string[] }).statuses).toEqual(statuses);
    await vault.flush();
    const config = text(storage.files.get(".allmend/config.toml")?.data) ?? "";
    for (const name of statuses) expect(config).toContain(`"${name}"`);
    const again = (await wasm.openVault("v2", storage, undefined)) as WebVault;
    expect((again.summary() as { statuses: string[] }).statuses).toEqual(statuses);
  });

  it("creates a vault with the starter templates in the app's language (R-3.3.3, R-3.1.88)", async () => {
    const storage = new MemoryStorage();
    const vault = (await wasm.openVault("v2", storage, { init: { name: "Web", timezone: "UTC", locale: "de-CH" } })) as WebVault;
    const paths = (vault.templates() as { path: string }[]).map((t) => t.path).sort();
    expect(paths).toEqual(
      ["Agentenauftrag", "Einzelgespräch", "Entscheidungsprotokoll", "Projektsteckbrief", "Recherchenotiz", "Sitzungsnotizen", "Tagesnotiz", "Wochenrückblick"]
        .map((n) => `templates/${n}.md`)
        .sort(),
    );
    await vault.flush();
    const meeting = text(storage.files.get("templates/Sitzungsnotizen.md")?.data);
    expect(meeting).toMatch(/^# Sitzungsnotizen\n/);
    // de-CH never uses ß (SPEC 5).
    for (const path of paths) expect(text(storage.files.get(path)?.data)).not.toContain("ß");
    // Without a locale, the en-US set.
    const { vault: english } = await fresh();
    expect((english.templates() as { path: string }[]).map((t) => t.path)).toContain("templates/Meeting notes.md");
  });

  it("creates a vault without the starter templates or their folder when the user unticks them (R-3.6.149)", async () => {
    const init = { name: "Web", timezone: "UTC", locale: "de-CH" };
    const paths = (v: WebVault) => (v.templates() as { path: string }[]).map((t) => t.path).sort();
    const storage = new MemoryStorage();
    const without = (await wasm.openVault("v2", storage, { init: { ...init, starters: false } })) as WebVault;
    expect(without.templates()).toEqual([]);
    await without.flush();
    expect([...storage.files.keys()].filter((p) => p.startsWith("templates/"))).toEqual([]);
    expect([...storage.folders].filter((p) => p === "templates" || p.startsWith("templates/"))).toEqual([]);
    // Ticked (`true`) writes the same set as leaving the option out.
    const ticked = (await wasm.openVault("v2", new MemoryStorage(), { init: { ...init, starters: true } })) as WebVault;
    const omitted = (await wasm.openVault("v2", new MemoryStorage(), { init })) as WebVault;
    expect(paths(ticked)).toHaveLength(8);
    expect(paths(ticked)).toEqual(paths(omitted));
  });

  it("rejects invalid init statuses as `invalid` and writes nothing (R-3.1.65)", async () => {
    for (const statuses of [["A", "a"], [""]]) {
      const storage = new MemoryStorage();
      await expect(wasm.openVault("v2", storage, { init: { name: "Web", timezone: "UTC", statuses } })).rejects.toMatchObject({ code: "invalid" });
      expect(storage.files.size).toBe(0);
    }
  });

  it("writes ops as the app and flushes them (R-3.12.5)", async () => {
    const { vault, storage, client } = await fresh();
    await client.flush();
    const inbox = vault.readNote("Inbox.md") as { hash: string; text: string };
    const written = await client.write((v) =>
      v.applyOps([
        { kind: "write_note", vault: "v1", path: "Inbox.md", expected: inbox.hash, text: "# Inbox\n\n- [ ] Call Bob @p(high)\n" },
      ]),
    );
    expect(written.conflicts).toEqual([]);
    expect(text(storage.files.get("Inbox.md")?.data)).toBe("# Inbox\n\n- [ ] Call Bob @p(high)\n");
    const result = vault.queryTasks({ kind: "builtin", view: "inbox" }) as { ok: boolean; tasks: { title: string; priority: string | null }[] };
    expect(result.tasks.map((t) => [t.title, t.priority])).toEqual([["Call Bob", "high"]]);
    const bad = vault.queryTasks({ kind: "query", text: "bogus:1" }) as { ok: boolean; error: { kind: string } };
    // R-3.10.19, R-3.10.18: `status_fixed` and `defaults` are always present.
    expect(bad).toEqual({ ok: false, error: { kind: "unknown_key", start: 0, end: 5 }, status_fixed: false, defaults: null });
    await client.write((v) => v.applyOps([{ kind: "complete", task: { vault: "v1", path: "Inbox.md", line: 3, id: null } }]));
    expect(text(storage.files.get("Inbox.md")?.data)).toMatch(/- \[x\] Call Bob/);
    const feed = vault.history({ limit: 1 }) as { actor: string }[];
    expect(feed[0]?.actor).toBe("app");
    // R-3.6.23: the sidebar's count of unreviewed changes is what the feed's filter lists.
    expect(vault.historyUnreviewedCount()).toBe((vault.history({ unreviewed: true }) as unknown[]).length);
    expect(() => vault.applyOps([{ kind: "nonsense" }])).toThrow();
    let missing: unknown = null;
    expect(() => {
      try {
        vault.readNote("missing.md");
      } catch (e) {
        missing = e;
        throw e;
      }
    }).toThrow();
    expect(missing).toMatchObject({ code: "notFound" });
  });

  it("lists the agents and writes an agent's identity to config.toml (R-3.3.88, R-3.10.33)", async () => {
    const { vault, storage, client } = await fresh();
    await client.write((v) =>
      v.applyOps([{ kind: "write_note", vault: "v1", path: "Inbox.md", expected: (v.readNote("Inbox.md") as { hash: string }).hash, text: "# Inbox\n- [ ] Draft @assign(agent:claude)\n" }]),
    );
    type Summary = { name: string; label: string | null; color: string; color_set: boolean; claim: string; configured: boolean; assigned: { title: string }[] };
    const claude = (v: WebVault) => (v.listAgents() as Summary[]).find((a) => a.name === "claude");
    const [first] = vault.listAgents() as Record<string, unknown>[];
    expect(Object.keys(first ?? {}).sort()).toEqual(
      ["assigned", "claim", "color", "color_set", "configured", "counts", "label", "last_change", "name", "presence", "stale", "vault", "waiting", "working"],
    );
    expect(first).toMatchObject({ vault: "v1", name: "claude", label: null, color_set: false, claim: "assigned", configured: false, presence: null, last_change: null, counts: { working: 0, stale: 0, waiting: 0, assigned: 1 } });
    expect(claude(vault)?.assigned.map((t) => t.title)).toEqual(["Draft"]);

    await client.write((v) => v.setAgent("claude", { label: "Claude", color: "teal", claim: "unassigned" }));
    await client.flush();
    const config = () => text(storage.files.get(".allmend/config.toml")?.data) ?? "";
    expect(config()).toContain('[agents.claude]\nlabel = "Claude"\ncolor = "teal"\nclaim = "unassigned"\n');
    const again = (await wasm.openVault("v1", storage, undefined)) as WebVault;
    expect(claude(again)).toMatchObject({ label: "Claude", color: "teal", color_set: true, claim: "unassigned", configured: true });

    // A key absent, or `undefined` as JSON drops it, leaves it; `null` removes it.
    again.setAgent("claude", {});
    again.setAgent("claude", { label: undefined });
    expect(claude(again)?.label).toBe("Claude");
    again.setAgent("claude", { label: null });
    expect(claude(again)?.label).toBeNull();
    expect(claude(again)?.color).toBe("teal");

    // Refused as `invalid`, nothing changed: no agent name, no display name, a null claim.
    expect(thrown(() => again.setAgent("not an agent", {}))).toMatchObject({ code: "invalid" });
    expect(thrown(() => again.setAgent("claude", { label: " padded " }))).toMatchObject({ code: "invalid" });
    expect(thrown(() => again.setAgent("claude", { claim: null }))).toMatchObject({ code: "invalid" });
    expect(claude(again)).toMatchObject({ color: "teal", claim: "unassigned" });
  });

  it("lists and writes the vault's people in the app's shapes, with the core's refusals (R-3.10.45, R-3.10.46)", async () => {
    const { vault, storage, client } = await fresh();
    await client.write((v) =>
      v.applyOps([{ kind: "write_note", vault: "v1", path: "Inbox.md", expected: (v.readNote("Inbox.md") as { hash: string }).hash, text: "# Inbox\n- [ ] Plan @assign(lee-chen)\n" }]),
    );
    expect(vault.defaultPersonHandle("Lee Chen")).toBe("lee-chen");
    // `null` for no handle: the default one is written and returned.
    expect((await client.write((v) => v.addPerson("Lee Chen", null))).result).toBe("lee-chen");
    expect((await client.write((v) => v.addPerson("Sam", "sam"))).result).toBe("sam");
    expect(text(storage.files.get(".allmend/members.json")?.data)).toContain('"handle": "sam"');
    const file = vault.peopleFile() as Record<string, unknown>;
    expect(Object.keys(file).sort()).toEqual(["collaborators", "damaged", "members_as_of", "skipped", "synced", "vault"]);
    expect(file).toEqual({
      vault: "v1",
      synced: false,
      collaborators: [
        { handle: "lee-chen", name: "Lee Chen", open_tasks: 1 },
        { handle: "sam", name: "Sam", open_tasks: 0 },
      ],
      damaged: null,
      skipped: [],
      members_as_of: null,
    });
    const people = vault.people() as Record<string, unknown>[];
    expect(Object.keys(people[0] ?? {}).sort()).toEqual(["color", "former", "handle", "kind", "name", "open_tasks", "role", "sources", "vault"]);
    expect(people[0]).toEqual({ vault: "v1", handle: "lee-chen", name: "Lee Chen", kind: "person", sources: ["collaborator"], role: null, former: false, color: null, open_tasks: 1 });

    await client.write((v) => v.setPerson("sam", "Sam Meier"));
    expect((vault.peopleFile() as { collaborators: { name: string }[] }).collaborators[1]?.name).toBe("Sam Meier");
    await client.write((v) => v.removePerson("sam"));
    expect((vault.people() as { handle: string }[]).map((p) => p.handle)).toEqual(["lee-chen"]);

    // `null` for no label: the agent's table is written once.
    expect((await client.write((v) => v.registerAgent("claude", null))).result).toBe(true);
    expect((await client.write((v) => v.registerAgent("Claude", "Claude Code"))).result).toBe(false);
    expect(text(storage.files.get(".allmend/config.toml")?.data)).toContain('[agents.claude]\nclaim = "assigned"\n');
    expect((vault.people() as { handle: string; kind: string }[]).find((p) => p.kind === "agent")?.handle).toBe("agent:claude");

    // A damaged file is refused with `damagedMembersFile` until it is set aside.
    await storage.write(".allmend/members.json", new TextEncoder().encode("{ not json"));
    const damaged = (await wasm.openVault("v1", storage, undefined)) as WebVault;
    expect((damaged.peopleFile() as { damaged: string | null }).damaged).not.toBeNull();
    expect(thrown(() => damaged.addPerson("Mia", null))).toMatchObject({ code: "invalid", refusal: { kind: "damagedMembersFile" } });
    const aside = new VaultClient(damaged);
    const moved = (await aside.write((v) => v.setAsideMembersFile())).result as string;
    expect(moved).toMatch(/^\.allmend\/members\.json\.damaged-\d{8}T\d{6}Z$/);
    expect(text(storage.files.get(moved)?.data)).toBe("{ not json");
    expect(storage.files.has(".allmend/members.json")).toBe(false);

    // A vault on a sync server refuses collaborator writes with `syncedVault`.
    await storage.write(".allmend/local/remote.json", new TextEncoder().encode("{}"));
    const synced = (await wasm.openVault("v1", storage, undefined)) as WebVault;
    expect((synced.peopleFile() as { synced: boolean }).synced).toBe(true);
    expect(thrown(() => synced.addPerson("Mia", null))).toMatchObject({ code: "invalid", refusal: { kind: "syncedVault" } });
  });

  it("gives an agent's activity as plain objects and an empty read log, with the core's error codes (R-3.10.36, R-3.10.37)", async () => {
    const { storage, client } = await fresh();
    await client.write((v) =>
      v.applyOps([{ kind: "write_note", vault: "v1", path: "Plan.md", expected: null, text: "# Plan\n- [ ] Draft\n" }]),
    );
    await client.flush();
    // The web writes only as the app: make the change an agent's, as another device's synced
    // history would carry it, and open the vault again.
    const log = ".allmend/local/history/log.jsonl";
    const lines = (text(storage.files.get(log)?.data) ?? "").split("\n").filter((l) => l !== "");
    const plan = lines.findIndex((l) => (JSON.parse(l) as { path: string }).path === "Plan.md");
    expect(plan).toBeGreaterThanOrEqual(0);
    lines[plan] = JSON.stringify({ ...(JSON.parse(lines[plan] ?? "{}") as object), actor: "agent:claude" });
    await storage.write(log, new TextEncoder().encode(`${lines.join("\n")}\n`));
    const vault = (await wasm.openVault("v1", storage, undefined)) as WebVault;

    const activity = vault.agentActivity() as unknown[];
    expect(activity).toHaveLength(1);
    const [claude] = activity as { vault: string; name: string; days: unknown[]; week: unknown }[];
    expect(claude?.constructor).toBe(Object);
    expect(claude).toMatchObject({ vault: "v1", name: "claude" });
    expect(claude?.days).toHaveLength(7);
    // The flattened counts reach JS as plain objects, never as a Map.
    for (const day of claude?.days ?? []) {
      expect(day).not.toBeInstanceOf(Map);
      expect(Object.keys(day as object).sort()).toEqual(["asked", "completed", "created", "day", "edited"]);
    }
    expect(claude?.days.at(-1)).toMatchObject({ completed: 0, created: 1, edited: 1, asked: 0 });
    expect(claude?.week).not.toBeInstanceOf(Map);
    expect(claude?.week).toEqual({ completed: 0, created: 1, edited: 1, asked: 0 });

    // The web keeps no read log; an absent or `undefined` filter field is no filter.
    expect(vault.agentReads({})).toEqual([]);
    expect(vault.agentReads({ actor: "agent:claude", since: undefined })).toEqual([]);
    expect(thrown(() => vault.agentReads({ since: "not a time" }))).toMatchObject({ code: "invalid" });
  });

  it("gives the link graph, note health and stats in the app's shapes, with the core's error codes (R-3.10.47)", async () => {
    const { vault, client } = await fresh();
    await client.write((v) =>
      v.applyOps([
        { kind: "write_note", vault: "v1", path: "Plan.md", expected: null, text: "# Plan\n\n[[Venue]] [[Nowhere]]\n- [ ] Book @due(2020-01-01)\n" },
        { kind: "write_note", vault: "v1", path: "Venue.md", expected: null, text: "# Venue\n" },
      ]),
    );
    const graph = vault.graph({ centre: "Plan.md", tasks: true }) as { nodes: Record<string, unknown>[]; edges: Record<string, unknown>[] };
    expect(graph.nodes.map((n) => [n.kind, n.title])).toEqual([
      ["note", "Plan"],
      ["note", "Venue"],
      ["task", "Book"],
    ]);
    expect(Object.keys(graph.nodes[0] ?? {}).sort()).toEqual(["backlinks", "depth", "kind", "notes", "path", "status", "task", "title"]);
    expect(graph.edges).toContainEqual({ from: 0, to: 1, kind: "link", count: 1 });
    expect(thrown(() => vault.graph({ centre: "Gone.md" }))).toMatchObject({ code: "notFound" });
    expect(thrown(() => vault.graph({ depth: 4 }))).toMatchObject({ code: "invalid" });
    const broken = vault.noteHealth({ kind: "broken" }) as { items: { link: { target: string } }[]; next: string | null };
    expect(broken.items.map((i) => i.link.target)).toEqual(["Nowhere"]);
    expect(broken.next).toBeNull();
    // The flattened counts reach JS as a plain object, never as a Map.
    const notes = vault.stats({ kind: "notes" }) as Record<string, unknown>;
    expect(notes).not.toBeInstanceOf(Map);
    expect(notes).toMatchObject({ kind: "notes", links: 1, broken: 1 });
    const tasks = vault.stats({ kind: "tasks", days: 3 }) as { totals: Record<string, number>; done_per_day: unknown[] };
    expect(tasks.totals).toMatchObject({ open: 1, overdue: 1 });
    expect(tasks.done_per_day).toHaveLength(3);
    const actors = vault.stats({ kind: "actors" }) as { actors: { actor: string; totals: Record<string, number> }[] };
    expect(actors.actors.find((a) => a.actor === "app")?.totals.created).toBe(1);
    expect(thrown(() => vault.stats({ kind: "tasks", days: 0 }))).toMatchObject({ code: "invalid" });
  });

  it("restores what an outside write overwrote, and refuses what it cannot (R-3.10.32)", async () => {
    const { vault, storage, client } = await fresh();
    await client.flush();
    const plan = "# Plan\n\n- [ ] Draft\n";
    await client.write((v) => v.applyOps([{ kind: "write_note", vault: "v1", path: "Plan.md", expected: null, text: plan }]));
    const own = vault.readNote("Plan.md") as { hash: string };
    await client.write((v) =>
      v.applyOps([{ kind: "write_note", vault: "v1", path: "Plan.md", expected: own.hash, text: `${plan}- [ ] Sam's idea\n` }]),
    );
    // Another program writes the note from its copy before the person's line.
    await storage.write("Plan.md", new TextEncoder().encode("# Plan\n\n- [ ] Draft @p(high)\n"));
    await client.refresh();
    const [entry] = vault.history({ limit: 1 }) as { id: string; actor: string; overwrote: { restored: boolean } | null }[];
    expect(entry?.actor).toBe("external");
    expect(entry?.overwrote?.restored).toBe(false);
    const restored = await client.write((v) => v.restore(entry?.id ?? "") as { changes: unknown[]; merges: unknown[] });
    expect(restored.conflicts).toEqual([]);
    expect(restored.result.changes).toHaveLength(1);
    expect(restored.result.merges).toEqual([]);
    expect(text(storage.files.get("Plan.md")?.data)).toBe("# Plan\n\n- [ ] Draft @p(high)\n- [ ] Sam's idea\n");
    // Errors keep the core's codes.
    expect(thrown(() => vault.restore("not-an-id"))).toMatchObject({ code: "invalid" });
    expect(thrown(() => vault.restore("c-0000000000000000000000"))).toMatchObject({ code: "notFound" });
  });

  it("reads a note's versions, restores one and lists and restores a deleted note in the app's shapes (R-3.10.41)", async () => {
    type Versions = { vault: string; path: string; more: boolean; groups: { actor: string; versions: { change: string; hash: string | null; current: boolean; available: boolean }[] }[] };
    const { vault, storage, client } = await fresh();
    await client.flush();
    const put = (text: string, expected: string | null) =>
      client.write((v) => v.applyOps([{ kind: "write_note", vault: "v1", path: "Plan.md", expected, text }]));
    await put("# Plan\n\nOne\n", null);
    const first = vault.readNote("Plan.md") as { hash: string };
    await put("# Plan\n\nOne\nTwo\n", first.hash);
    const now = vault.readNote("Plan.md") as { hash: string };
    const all = vault.noteVersions("Plan.md", undefined) as Versions;
    expect([all.vault, all.path, all.more]).toEqual(["v1", "Plan.md", false]);
    const versions = all.groups.flatMap((g) => g.versions);
    expect(versions.map((v) => [v.hash, v.current, v.available])).toEqual([
      [now.hash, true, true],
      [first.hash, false, true],
    ]);
    const [newest, older] = versions.map((v) => v.change);
    // The limit crosses the boundary: newest first, `more` for the rest.
    const page = vault.noteVersions("Plan.md", 1) as Versions;
    expect(page.groups.flatMap((g) => g.versions.map((v) => v.change))).toEqual([newest]);
    expect(page.more).toBe(true);
    const read = vault.readVersion("Plan.md", older ?? "") as { change: string; path: string; text: string; hash: string; compare: { kind: string; text: string }[] };
    expect([read.change, read.path, read.text, read.hash]).toEqual([older, "Plan.md", "# Plan\n\nOne\n", first.hash]);
    expect(read.compare).toEqual([
      { kind: "same", text: "# Plan" },
      { kind: "same", text: "" },
      { kind: "same", text: "One" },
      { kind: "added", text: "Two" },
    ]);
    // A stale or malformed hash writes nothing; the hash as read restores.
    expect(thrown(() => vault.restoreVersion("Plan.md", older ?? "", first.hash))).toMatchObject({ code: "conflict" });
    expect(thrown(() => vault.restoreVersion("Plan.md", older ?? "", "not-a-hash"))).toMatchObject({ code: "invalid" });
    expect(thrown(() => vault.readVersion("Plan.md", "not-an-id"))).toMatchObject({ code: "invalid" });
    const restored = await client.write((v) => v.restoreVersion("Plan.md", older ?? "", now.hash) as { change: string | null; changes: string[] });
    expect(restored.conflicts).toEqual([]);
    expect(restored.result.changes).toHaveLength(1);
    expect(text(storage.files.get("Plan.md")?.data)).toBe("# Plan\n\nOne\n");
    // A deleted note is listed with its delete, and restoring that (expected null) brings it back.
    await client.write((v) => v.applyOps([{ kind: "delete_note", path: "Plan.md" }]));
    expect(storage.files.has("Plan.md")).toBe(false);
    const deleted = vault.deletedNotes(undefined) as { vault: string; path: string; title: string | null; actor: string; change: string; deleted_at: string }[];
    expect(deleted.map((d) => [d.vault, d.path, d.title, d.actor])).toEqual([["v1", "Plan.md", "Plan", "app"]]);
    expect(vault.deletedNotes("2999-01-01T00:00:00Z")).toEqual([]);
    expect(thrown(() => vault.deletedNotes("yesterday"))).toMatchObject({ code: "invalid" });
    const back = await client.write((v) => v.restoreVersion("Plan.md", deleted[0]?.change ?? "", null) as { created: string | null });
    expect(back.result.created).toBe("Plan.md");
    expect(text(storage.files.get("Plan.md")?.data)).toBe("# Plan\n\nOne\n");
    expect(vault.deletedNotes(undefined)).toEqual([]);
  });

  it("lists the open conflicts in the app's shape and resolves one with resolve_conflict (R-3.6.24)", async () => {
    type Side = { text: string; actor: string; at: string };
    type Conflict = { id: string; vault: string; path: string; kind: string; line: number; keep_theirs: boolean; copy: string | null; mine: Side; theirs: Side };
    const { vault, storage, client } = await fresh();
    expect(vault.conflicts()).toEqual([]);
    const note = "# Plan\n\nThe venue is booked\n> [!conflict] Remote version — device:phone, 2026-11-25 14:02\n> The venue is cancelled\n\nOutro\n";
    await client.write((v) => v.applyOps([{ kind: "write_note", vault: "v1", path: "Plan.md", expected: null, text: note }]));
    const list = vault.conflicts() as Conflict[];
    expect(list).toHaveLength(1);
    const c = list[0] as Conflict;
    expect(Object.keys(c).sort()).toEqual(["copy", "id", "keep_theirs", "kind", "line", "mine", "note_title", "path", "span", "theirs", "vault"]);
    // No merge record wrote it here, so Keep theirs of a text callout is off; `copy` is null.
    expect([c.vault, c.path, c.kind, c.line, c.keep_theirs, c.copy]).toEqual(["v1", "Plan.md", "text", 4, false, null]);
    expect(c.theirs).toEqual({ text: "The venue is cancelled\n", actor: "device:phone", at: "2026-11-25T14:02:00Z" });
    expect([c.mine.text, c.mine.actor, typeof c.mine.at]).toEqual(["The venue is booked\n", "app", "string"]);
    expect(Number.isNaN(Date.parse(c.mine.at))).toBe(false);
    // An id no longer in the note is notFound, and nothing is written.
    await expect(
      client.write((v) => v.applyOps([{ kind: "resolve_conflict", vault: "v1", path: "Plan.md", conflict: "k-000000000000", keep: "mine" }])),
    ).rejects.toMatchObject({ code: "notFound" });
    await client.write((v) => v.applyOps([{ kind: "resolve_conflict", vault: "v1", path: "Plan.md", conflict: c.id, keep: "mine" }]));
    expect(text(storage.files.get("Plan.md")?.data)).toBe("# Plan\n\nThe venue is booked\n\nOutro\n");
    expect(vault.conflicts()).toEqual([]);
  });

  it("undoes the app's changes since a time and takes the bulk undo back, in the app's shapes (R-3.10.42)", async () => {
    type Bulk = { vault: string; dry_run: boolean; until: string; undone: { change: string; path: string; undo: string | null }[]; skipped: unknown[] };
    const { vault, storage, client } = await fresh();
    await client.flush();
    // Past the init's own writes, so only this test's are undone.
    await new Promise((r) => setTimeout(r, 5));
    const since = new Date().toISOString();
    await new Promise((r) => setTimeout(r, 5));
    await client.write((v) => v.applyOps([{ kind: "write_note", vault: "v1", path: "Plan.md", expected: null, text: "# Plan\n" }]));
    await client.write((v) => v.applyOps([{ kind: "write_note", vault: "v1", path: "Ideas.md", expected: null, text: "# Ideas\n" }]));
    const records = () => (text(storage.files.get(".allmend/local/history/log.jsonl")?.data) ?? "").split("\n").filter((l) => l !== "").length;
    const count = records();
    const dry = vault.undoSince({ since, until: undefined, actor: "app" }, true) as Bulk;
    expect([dry.vault, dry.dry_run, dry.skipped]).toEqual(["v1", true, []]);
    expect(dry.undone.map((u) => [u.path, u.undo])).toEqual([
      ["Ideas.md", null],
      ["Plan.md", null],
    ]);
    await client.flush();
    expect(records()).toBe(count);
    expect(storage.files.has("Plan.md")).toBe(true);
    // The kind alone works too; neither an actor nor a kind is refused.
    expect((vault.undoSince({ since, actorKind: "people" }, true) as Bulk).undone).toHaveLength(2);
    expect(thrown(() => vault.undoSince({ since }, true))).toMatchObject({ code: "invalid" });
    const run = await client.write((v) => v.undoSince({ since, until: dry.until, actor: "app" }, false) as Bulk);
    expect(run.result.dry_run).toBe(false);
    expect(run.result.undone.map((u) => u.change)).toEqual(dry.undone.map((u) => u.change));
    expect(storage.files.has("Plan.md")).toBe(false);
    expect(storage.files.has("Ideas.md")).toBe(false);
    // "Undo" of the bulk undo: its undos' own changes.
    const undos = run.result.undone.map((u) => u.undo ?? "");
    expect(thrown(() => vault.undoChanges(["not-an-id"], true))).toMatchObject({ code: "invalid" });
    expect(thrown(() => vault.undoChanges(["c-0000000000000000000000"], true))).toMatchObject({ code: "notFound" });
    const back = await client.write((v) => v.undoChanges(undos, false) as Bulk);
    expect(back.result.undone).toHaveLength(2);
    expect(text(storage.files.get("Plan.md")?.data)).toBe("# Plan\n");
    expect(text(storage.files.get("Ideas.md")?.data)).toBe("# Ideas\n");
  });

  it("gives a task's context pack in the shape the app's types declare, with the core's error codes (R-3.10.34)", async () => {
    const { vault, client } = await fresh();
    await client.write((v) =>
      v.applyOps([
        { kind: "write_note", vault: "v1", path: "Plan.md", expected: null, text: "# Plan\n- [ ] Draft the shortlist @id(t-plan)\n  See [[Venue]].\n" },
        { kind: "write_note", vault: "v1", path: "Venue.md", expected: null, text: "# Venue\n80 people.\n" },
      ]),
    );
    const task = { vault: "v1", path: "Plan.md", line: 2, id: "t-plan" };
    const pack = vault.getTaskContext(task, { exclude: [] }) as Record<string, unknown>;
    // Text and links, no budget (decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links).
    expect(Object.keys(pack).sort()).toEqual(["items", "task"]);
    expect(pack.task).toEqual({ id: "t-plan", path: "Plan.md", line: 2, title: "Draft the shortlist" });
    type Item = Record<string, unknown> & { tier: string; path: string; reason: { kind: string } };
    const items = pack.items as Item[];
    // Each item carries `name`, what `exclude` takes (SPEC R-3.3.89, R-3.10.34; review finding
    // vault-core-session#2).
    expect(Object.keys(items[0] ?? {}).sort()).toEqual(["heading", "id", "kind", "line", "name", "path", "reason", "text", "tier", "title"]);
    expect(items[0]).toMatchObject({ kind: "task", tier: "task", reason: { kind: "task" }, id: "t-plan", name: "t-plan" });
    // A linked note is a link: its content is not in the pack.
    expect(items.find((i) => i.path === "Venue.md")).toMatchObject({ kind: "note", tier: "linked", reason: { kind: "linked" }, text: "", name: "Venue.md" });
    // Left out by name: the note goes, and `include` keeps only the tiers named.
    const without = vault.getTaskContext(task, { exclude: ["Venue.md"] }) as { items: Item[] };
    expect(without.items.map((i) => i.path)).not.toContain("Venue.md");
    const onlyTask = vault.getTaskContext(task, { include: ["attached"] }) as { items: Item[] };
    expect(onlyTask.items.map((i) => i.tier)).toEqual(["task"]);
    // Errors keep the core's codes and fields.
    expect(thrown(() => vault.getTaskContext(task, { include: ["nope"] }))).toMatchObject({ code: "invalid", field: "include" });
    expect(thrown(() => vault.getTaskContext({ vault: "v1", path: "Plan.md", line: 9, id: "t-gone" }, {}))).toMatchObject({ code: "notFound" });
  });

  it("keeps a CRLF note's line endings when the editor saves LF text (R-3.1.4, R-3.6.20)", async () => {
    const { vault, storage, client } = await fresh();
    await client.flush();
    await storage.write("Plan.md", new TextEncoder().encode("# Plan\r\n\r\n- [ ] Draft\r\n- [ ] Send\r\n"));
    await client.refresh();
    const plan = vault.readNote("Plan.md") as { hash: string };
    // What the editor sends: its own LF text, one line edited and one added.
    await client.write((v) =>
      v.applyOps([{ kind: "write_note", vault: "v1", path: "Plan.md", expected: plan.hash, text: "# Plan\n\n- [ ] Draft the copy\n- [ ] Send\nNew line\n" }]),
    );
    // The added line takes the note's ending, CRLF (R-3.1.4 as changed on 2026-11-27; LF before).
    expect(text(storage.files.get("Plan.md")?.data)).toBe("# Plan\r\n\r\n- [ ] Draft the copy\r\n- [ ] Send\r\nNew line\r\n");
  });

  it("never overwrites a note changed outside the tab (R-3.12.2, R-3.12.3)", async () => {
    const { vault, storage, client } = await fresh();
    await client.flush();
    const inbox = vault.readNote("Inbox.md") as { hash: string };
    vault.applyOps([{ kind: "write_note", vault: "v1", path: "Inbox.md", expected: inbox.hash, text: "# Inbox\n\n- [ ] Mine\n" }]);
    await storage.write("Inbox.md", new TextEncoder().encode("# Inbox\n\n- [ ] Theirs\n"));
    const report = await client.flush();
    expect(report.conflicts).toEqual(["Inbox.md"]);
    expect(text(storage.files.get("Inbox.md")?.data)).toBe("# Inbox\n\n- [ ] Theirs\n");
    expect((vault.readNote("Inbox.md") as { text: string }).text).toBe("# Inbox\n\n- [ ] Theirs\n");
    // An agent edits a note directly; a refresh takes it in.
    await storage.write("Agent.md", new TextEncoder().encode("# Agent\n\n- [ ] From the agent\n"));
    const refreshed = await client.refresh();
    expect(refreshed.changed).toEqual(["Agent.md"]);
    const tasks = vault.queryTasks({ kind: "query", text: "agent" }) as { tasks: { title: string }[] };
    expect(tasks.tasks.map((t) => t.title)).toEqual(["From the agent"]);
    expect((vault.history({ limit: 1 }) as { actor: string }[])[0]?.actor).toBe("external");
    expect((await client.refresh()).changed).toEqual([]);
  });

  it("never takes a note this tab wrote during a walk for one removed (R-3.12.3)", async () => {
    // Decision 2026-12-09-a-web-refresh-walks-the-folder-beside-reads: the walk runs beside the
    // client's queue, so this tab can write while it runs; a walk that missed the new note must
    // not be applied, or the note would be taken for one removed outside the tab.
    const { vault, storage, client } = await fresh();
    await client.flush();
    const before = await vault.listFolder();
    await client.write((v) => v.applyOps([{ kind: "write_note", vault: "v1", path: "New.md", expected: null, text: "# New\n\n- [ ] Keep me\n" }]));
    const report = await vault.refreshFrom(before);
    expect(report.changed).toEqual([]);
    expect((vault.readNote("New.md") as { text: string }).text).toBe("# New\n\n- [ ] Keep me\n");
    expect(text(storage.files.get("New.md")?.data)).toBe("# New\n\n- [ ] Keep me\n");
    // A walk made after the last write is applied as it is: an outside edit comes in.
    await storage.write("Agent.md", new TextEncoder().encode("# Agent\n"));
    const now = await vault.listFolder();
    expect((await vault.refreshFrom(now)).changed).toEqual(["Agent.md"]);
    // An older walk, made before a later one was applied, is not applied after it.
    const old = await vault.listFolder();
    await storage.write("Late.md", new TextEncoder().encode("# Late\n"));
    expect((await vault.refreshFrom(await vault.listFolder())).changed).toEqual(["Late.md"]);
    expect((await vault.refreshFrom(old)).changed).toEqual([]);
    expect((vault.readNote("Late.md") as { text: string }).text).toBe("# Late\n");
  });

  it("never applies a walk while this tab's changes are still pending (R-3.12.3)", async () => {
    // Decision 2026-12-09-a-web-refresh-walks-the-folder-beside-reads: a walk made before an
    // unflushed write has a current generation but lacks the note; it is walked again after a flush.
    const { vault, storage, client } = await fresh();
    await client.flush();
    const listing = await vault.listFolder();
    vault.applyOps([{ kind: "write_note", vault: "v1", path: "New.md", expected: null, text: "# New\n\n- [ ] Pending\n" }]);
    expect(storage.files.has("New.md")).toBe(false);
    const report = await vault.refreshFrom(listing);
    expect(report.changed).toEqual([]);
    expect((vault.readNote("New.md") as { text: string }).text).toBe("# New\n\n- [ ] Pending\n");
    expect(text(storage.files.get("New.md")?.data)).toBe("# New\n\n- [ ] Pending\n");
  });

  it("makes empty folders in the storage and takes in others' (R-3.10.15)", async () => {
    // "New folder" makes a real, empty folder (product owner, 2026-11-27).
    const { vault, storage, client } = await fresh();
    const made = await client.write((v) => v.applyOps([{ kind: "create_folder", path: "Ideas/Later" }]));
    expect(made.result).toMatchObject({ created: "Ideas/Later", changes: [] });
    expect(await storage.emptyFolders()).toEqual(["Ideas", "Ideas/Later"]);
    const tree = vault.listFolders(undefined) as { path: string; folders: string[] }[];
    expect(tree.find((f) => f.path === "Ideas")?.folders).toEqual(["Ideas/Later"]);
    const again = (await wasm.openVault("v1", storage, undefined)) as WebVault;
    expect((again.listFolders(undefined) as { path: string }[]).map((f) => f.path)).toContain("Ideas/Later");
    // Made and removed in another tab: a refresh takes both in.
    await storage.createFolder("Elsewhere");
    await storage.removeFolder("Ideas/Later");
    const refreshed = await client.refresh();
    expect(refreshed).toEqual({ changed: [], foldersChanged: true });
    const paths = (vault.listFolders(undefined) as { path: string }[]).map((f) => f.path);
    expect(paths).toContain("Elsewhere");
    expect(paths).not.toContain("Ideas/Later");
    expect((await client.refresh()).foldersChanged).toBe(false);
    // Deleting it removes it from the storage too.
    await client.write((v) => v.applyOps([{ kind: "delete_folder", path: "Elsewhere" }]));
    expect(await storage.emptyFolders()).toEqual(["Ideas"]);
  });

  it("reads numeric dates in the date order given (R-3.7.12)", async () => {
    const { vault, client } = await fresh();
    const due = (order?: string | null) => (vault.capturePreview("Pay rent 03/04/2027", [], "en-US", order as never) as { due: string }).due;
    expect(due()).toBe("2027-03-04");
    expect(due(null)).toBe("2027-03-04");
    expect(due("dmy")).toBe("2027-04-03");
    expect(thrown(() => vault.capturePreview("x", [], "en-US", "ydm" as never))).toMatchObject({ code: "invalid" });
    const saved = await client.write((v) =>
      v.capture({ vault: "v1", text: "Pay rent 3.4.2027", ignored: [], locale: "en-US", date_order: "dmy" }),
    );
    const task = vault.getTask((saved.result as { task: unknown }).task) as { task: { due: string } };
    expect(task.task.due).toBe("2027-04-03");
  });

  it("previews and saves captures, searches and lists (R-3.12.5)", async () => {
    const { vault, storage, client } = await fresh();
    const preview = vault.capturePreview("Call Bob tomorrow p1", [], "en-GB") as { title: string; chips: { field: string }[] };
    expect(preview.title).toBe("Call Bob");
    expect(preview.chips.map((c) => c.field)).toContain("due");
    const saved = await client.write((v) => v.capture({ vault: "v1", text: "Call Bob tomorrow p1", ignored: [], locale: "en-GB" }));
    expect(saved.result).toMatchObject({ task: { vault: "v1", path: "Inbox.md" } });
    expect((vault.suggest("call", ["tasks"]) as unknown[]).length).toBe(1);
    // R-3.2.29: the web build's ranked search matches as the suggestion search does, unranked,
    // with snippets and highlights.
    const ranked = vault.search({ text: "cal", kind: "tasks" }) as { hits: { kind: string; title: string; snippet: string; highlights: { start: number; end: number }[] }[]; total: number };
    expect(ranked.total).toBe(1);
    expect(ranked.hits[0]).toMatchObject({ kind: "task", title: "Call Bob", snippet: "Call Bob" });
    expect(ranked.hits[0]?.highlights).toEqual([{ start: 0, end: 4 }]);
    // `allmend init` writes Today, Upcoming and By project (R-3.3.3; was 2 before
    // docs/decisions/2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.md).
    expect((vault.listViews() as { title: string }[]).map((v) => v.title).sort()).toEqual(["By project", "Today", "Upcoming"]);
    expect(vault.listProjects()).toEqual([]);
    expect(vault.listAssignees()).toEqual([]);
    expect(vault.backlinks("Inbox.md")).toEqual([]);
    // R-3.2.22, R-3.6.19: links resolve in the core, also by words only in the path.
    await storage.write("areas/web/index.md", new TextEncoder().encode("# Overview\n"));
    await client.refresh();
    expect(vault.suggest("areas", ["notes"])).toEqual([]);
    // R-3.2.24: the note a link is being written in is not among its own suggestions.
    // A second note that matches stays among them: only `from` is left out.
    await storage.write("areas/web/overview.md", new TextEncoder().encode("# Overview notes\n"));
    await client.refresh();
    const paths = (hits: unknown) => (hits as { path: string }[]).map((h) => h.path);
    const found = paths(vault.suggest("overview", ["notes"]));
    expect(found[0]).toBe("areas/web/index.md");
    expect(found).toContain("areas/web/overview.md");
    const without = paths(vault.suggest("overview", ["notes"], "areas/web/index.md"));
    expect(without).toEqual(found.filter((p) => p !== "areas/web/index.md"));
    expect(without).toContain("areas/web/overview.md");
    // A limit keeps the whole answer's first hits.
    expect(paths(vault.suggest("overview", ["notes"], null, 1))).toEqual(found.slice(0, 1));
    expect(paths(vault.suggest("overview", ["notes"], undefined, 10))).toEqual(found);
    // A `from` that is no vault path is refused.
    expect(thrown(() => vault.suggest("overview", ["notes"], "../x.md"))).toMatchObject({ code: "invalid" });
    expect(vault.resolveLink("Inbox.md", { kind: "note", syntax: "wiki", target: "areas/web/index" })).toEqual({ note: "areas/web/index.md" });
    expect(vault.resolveLink("Inbox.md", { kind: "note", syntax: "wiki", target: "Nowhere" })).toBeNull();
    // A task link: `{task: [path, index]}`, the tuple app/src/core/types.ts LinkTarget reads.
    await storage.write("areas/web/tasks.md", new TextEncoder().encode("- [ ] Ship it @id(t-8f2k)\n"));
    await client.refresh();
    expect(vault.resolveLink("Inbox.md", { kind: "task", syntax: "wiki", target: "t-8f2k" })).toEqual({ task: ["areas/web/tasks.md", 0] });
  });

  it("writes links, gives their chips' states and preview cards in the app's shapes (R-3.10.38)", async () => {
    const { vault, storage, client } = await fresh();
    const plan = "# Plan\n\nSee **this** and [[Inbox]].\n\n## Budget\n\n- [ ] Book the venue @id(t-book)\n";
    await storage.write("Plan.md", new TextEncoder().encode(plan));
    await storage.write("photo.heic", new Uint8Array([1, 2, 3]));
    await client.refresh();
    // linkFor: the tagged `LinkTo`, `text` null or a string, `inTableCell`.
    expect(vault.linkFor("Inbox.md", { kind: "note", path: "Plan.md" }, null, false)).toBe("[[Plan]]");
    expect(vault.linkFor("Inbox.md", { kind: "note", path: "Plan.md", heading: undefined }, "the plan", false)).toBe("[[Plan|the plan]]");
    expect(vault.linkFor("Inbox.md", { kind: "note", path: "Plan.md", heading: "Budget" }, null, false)).toBe("[[Plan#Budget]]");
    expect(vault.linkFor("Inbox.md", { kind: "note", path: "Plan.md" }, "the plan", true)).toBe("[[Plan]]");
    expect(vault.linkFor("Inbox.md", { kind: "task", id: "t-book" }, null, false)).toBe("[[@t-book]]");
    expect(vault.linkFor("Inbox.md", { kind: "web", address: "https://example.org" }, "Example", false)).toBe("[Example](https://example.org)");
    expect(thrown(() => vault.linkFor("Inbox.md", { kind: "note", path: "Plan.md" }, "a[b", false))).toMatchObject({ code: "invalid", field: "text" });
    expect(thrown(() => vault.linkFor("Inbox.md", { kind: "note", path: "Nope.md" }, null, false))).toMatchObject({ code: "notFound" });
    expect(thrown(() => vault.linkFor("Inbox.md", { kind: "task", id: "t-none" }, null, false))).toMatchObject({ code: "notFound" });
    expect(thrown(() => vault.linkFor("Inbox.md", { kind: "folder", path: "x" }, null, false))).toMatchObject({ code: "invalid" });
    // linkStates: one state per link, in order, with null (not undefined) where the app's types say so.
    expect(
      vault.linkStates("Inbox.md", [
        { kind: "note", syntax: "wiki", target: "Plan" },
        { kind: "note", syntax: "wiki", target: "Plan", heading: "budget" },
        { kind: "note", syntax: "wiki", target: "Plan", heading: "Nope" },
        { kind: "task", syntax: "wiki", target: "t-book" },
        { kind: "note", syntax: "wiki", target: "photo.heic" },
        { kind: "external", syntax: "markdown", target: "https://example.org" },
        { kind: "note", syntax: "wiki", target: "Nowhere" },
      ]),
    ).toEqual([
      { kind: "note", path: "Plan.md", title: "Plan", heading_found: null },
      { kind: "note", path: "Plan.md", title: "Plan", heading_found: true },
      { kind: "note", path: "Plan.md", title: "Plan", heading_found: false },
      { kind: "task", path: "Plan.md", line: 7, title: "Book the venue", status: "open", status_name: null, blocked: false, held_by: [] },
      { kind: "file", path: "photo.heic", file_kind: "image" },
      { kind: "web", address: "https://example.org" },
      { kind: "missing" },
    ]);
    expect(thrown(() => vault.linkStates("Inbox.md", [{ kind: "nope", syntax: "wiki", target: "Plan" }]))).toMatchObject({ code: "invalid" });
    // linkPreview: plain text parts, `folder: null` at the top, a task's detail, null for nothing.
    expect(vault.linkPreview("Inbox.md", { kind: "note", syntax: "wiki", target: "Plan" })).toEqual({
      kind: "note",
      path: "Plan.md",
      title: "Plan",
      folder: null,
      lines: [
        [{ kind: "text", text: "See this and " }, { kind: "link", text: "Inbox" }, { kind: "text", text: "." }],
        [{ kind: "text", text: "Budget" }],
        [{ kind: "text", text: "Book the venue" }],
      ],
    });
    expect(vault.linkPreview("Inbox.md", { kind: "task", syntax: "wiki", target: "t-book" })).toMatchObject({
      kind: "task",
      task: { task: { title: "Book the venue" } },
    });
    expect(vault.linkPreview("Inbox.md", { kind: "note", syntax: "wiki", target: "photo.heic" })).toEqual({ kind: "file", path: "photo.heic", file_kind: "image" });
    expect(vault.linkPreview("Inbox.md", { kind: "note", syntax: "wiki", target: "Nowhere" })).toBeNull();
    // embed (R-3.10.40): the section, its parse, its links' states, in the app's `Embed` shape.
    const section = vault.embed("Inbox.md", { kind: "embed", syntax: "wiki", target: "Plan", heading: "budget" });
    expect(section).toMatchObject({ kind: "note", path: "Plan.md", title: "Plan", heading: "Budget", line: 5, start_line: 7, text: "- [ ] Book the venue @id(t-book)\n", truncated: false, link_states: [], embeds: [] });
    expect(section.parsed.tasks).toHaveLength(1);
    expect(vault.embed("Inbox.md", { kind: "embed", syntax: "wiki", target: "Plan" })).toMatchObject({ kind: "note", heading: null, line: null, link_states: [{ kind: "note", path: "Inbox.md" }] });
    expect(vault.embed("Inbox.md", { kind: "embed", syntax: "wiki", target: "photo.heic" })).toEqual({ kind: "file", path: "photo.heic" });
    expect(vault.embed("Inbox.md", { kind: "embed", syntax: "wiki", target: "Nowhere" })).toEqual({ kind: "missing" });
  });

  it("reads the browser's time zone for times typed in a capture and stores them in UTC (R-3.1.62)", async () => {
    // The zone comes from Intl's resolved time zone (bindings.rs browser_zone); Node follows TZ.
    const before = process.env.TZ;
    process.env.TZ = "Europe/Berlin";
    try {
      expect(new Intl.DateTimeFormat().resolvedOptions().timeZone).toBe("Europe/Berlin");
      const { storage, client } = await fresh();
      // "Tomorrow" is read from the clock during the capture, so a run that crosses midnight
      // in Berlin accepts the day after either side of it.
      const tomorrowAt1pm = (now: Date) =>
        `@due(${new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 13, 0).toISOString().slice(0, 16)}Z)`;
      const dueBefore = tomorrowAt1pm(new Date());
      await client.write((v) => v.capture({ vault: "v1", text: "Call Bob tomorrow 1pm", ignored: [], locale: "en-GB" }));
      await client.flush();
      const dueAfter = tomorrowAt1pm(new Date());
      const inbox = text(storage.files.get("Inbox.md")?.data) ?? "";
      expect([dueBefore, dueAfter].some((due) => inbox.includes(due)), inbox).toBe(true);
    } finally {
      if (before === undefined) delete process.env.TZ;
      else process.env.TZ = before;
    }
  });

  it("lists by status, folders and projects, and saves with list defaults (R-3.10.19, R-3.10.18, R-3.10.14)", async () => {
    const { vault, storage, client } = await fresh();
    // A project is a folder marked in its index.md (R-3.1.36; docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
    await storage.write("projects/Web/index.md", new TextEncoder().encode("---\ntype: project\n---\n# Web\n- [ ] Open one\n- [x] Shipped @done(2026-11-20)\n"));
    await storage.write("notes/Ideas.md", new TextEncoder().encode("# Ideas\n"));
    await client.refresh();
    const project = { kind: "project", key: "web" };
    const done = vault.queryTasks(project, "done") as { tasks: { title: string }[]; status_fixed: boolean; defaults: { project: string } };
    expect(done.tasks.map((t) => t.title)).toEqual(["Shipped"]);
    expect(done.status_fixed).toBe(false);
    expect(done.defaults).toEqual({ project: "web" });
    const open = vault.queryTasks(project, null) as { tasks: { title: string }[] };
    expect(open.tasks.map((t) => t.title)).toEqual(["Open one"]);
    expect((vault.queryTasks(project, undefined) as { tasks: unknown[] }).tasks.length).toBe(1);
    // R-3.10.28: the "Assigned to" choice narrows the list; a row names its parent and progress (R-3.2.32).
    await storage.write("projects/Web/index.md", new TextEncoder().encode("---\ntype: project\n---\n# Web\n- [ ] Open one @assign(agent:claude)\n  - [x] Sub @done(2026-11-20)\n- [x] Shipped @done(2026-11-20)\n"));
    await client.refresh();
    const claude = vault.queryTasks(project, "all", { handle: "agent:claude" }) as { tasks: { title: string; progress: unknown; parent: unknown }[] };
    expect(claude.tasks.map((t) => [t.title, t.progress, t.parent])).toEqual([["Open one", { done: 1, total: 1 }, null]]);
    const nobody = vault.queryTasks(project, "all", "none") as { tasks: { title: string; parent: { title: string } | null }[] };
    expect(nobody.tasks.map((t) => [t.title, t.parent?.title ?? null])).toEqual([
      ["Sub", "Open one"],
      ["Shipped", null],
    ]);
    await storage.write("projects/Web/index.md", new TextEncoder().encode("---\ntype: project\n---\n# Web\n- [ ] Open one\n- [x] Shipped @done(2026-11-20)\n"));
    await client.refresh();
    // A bad status, assignee choice or root crosses the boundary as the `invalid` error the app reads `code` from.
    expect(thrown(() => vault.queryTasks(project, "sideways"))).toMatchObject({ code: "invalid" });
    expect(thrown(() => vault.queryTasks(project, "all", "everyone"))).toMatchObject({ code: "invalid" });
    expect(thrown(() => vault.queryTasks(project, "all", { who: "sam" }))).toMatchObject({ code: "invalid" });
    expect(thrown(() => vault.listFolders("../x"))).toMatchObject({ code: "invalid" });
    const folders = vault.listFolders(null) as { path: string; folders: string[] }[];
    // The projects folder is in the tree (product owner, 2026-11-27: "Project folders should be
    // first class notes in our new notes navigation tab."; R-3.10.14).
    // A new vault has its starter templates in `templates/` (R-3.3.3, R-3.1.88).
    expect(folders.map((f) => f.path)).toEqual(["", "notes", "projects", "projects/Web", "templates"]);
    expect((vault.listFolders("projects/Web") as { notes: { path: string }[] }[])[0]?.notes.map((n) => n.path)).toEqual(["projects/Web/index.md"]);
    expect(vault.listProjects()).toMatchObject([{ key: "web", folder: "projects/Web", index: "projects/Web/index.md" }]);
    const preview = vault.capturePreview("Fix bug #web", [], "en-GB") as { project: { key: string; exists: boolean } };
    // `token`: whether a typed `@project(key)` named the project, not a `#Name` (R-3.10.8; task
    // open-vaults-and-unknown-projects/01 added it to the preview).
    expect(preview.project).toEqual({ name: "web", key: "web", exists: true, token: false });
    const saved = await client.write((v) => v.capture({ vault: "v1", text: "Plan", ignored: [], locale: "en-GB", defaults: { project: "web", due: "2026-12-01" } }));
    expect(saved.result).toMatchObject({ task: { path: "projects/Web/index.md" }, created_project: null });
  });

  it("marks and unmarks a folder as a project, and makes new projects in the folder asked for (R-3.10.22, R-3.3.58)", async () => {
    const { vault, storage, client } = await fresh();
    await storage.write("Areas/Health/run.md", new TextEncoder().encode("- [ ] Run 5k\n"));
    await client.refresh();
    const marked = await client.write((v) => v.applyOps([{ kind: "mark_project", folder: "Areas/Health" }]));
    expect(marked.result).toMatchObject({ created: "Areas/Health/index.md" });
    expect(vault.listProjects()).toMatchObject([{ key: "health", folder: "Areas/Health" }]);
    expect(thrown(() => vault.applyOps([{ kind: "mark_project", folder: "Areas/Health" }]))).toMatchObject({ code: "invalid" });
    await client.write((v) => v.applyOps([{ kind: "unmark_project", folder: "Areas/Health" }]));
    expect(vault.listProjects()).toEqual([]);
    const made = await client.write((v) => v.applyOps([{ kind: "create_project", name: "Garden", folder: "Areas" }]));
    expect(made.result).toMatchObject({ created: "Areas/Garden/index.md" });
    const saved = await client.write((v) => v.capture({ vault: "v1", text: "Fix #Roof", ignored: [], locale: "en-GB", project_folder: "Areas" }));
    expect(saved.result).toMatchObject({ task: { path: "Areas/Roof/index.md" }, created_project: "roof" });
  });

  it("saves a capture under a task, as its last subtask, with the parent the app sends (R-3.6.158)", async () => {
    const { storage, client } = await fresh();
    await storage.write("Plan.md", new TextEncoder().encode("# Plan\n- [ ] Party\n  - [ ] Guests\n- [ ] Later\n"));
    await client.refresh();
    const parent = { vault: "v1", path: "Plan.md", line: 2, id: null };
    const saved = await client.write((v) => v.capture({ vault: "v1", text: "Cake tomorrow #Bakery", ignored: [], locale: "en-GB", parent }));
    expect(saved.result).toMatchObject({ task: { path: "Plan.md", line: 4 }, created_project: null, inbox: false });
    expect(text(storage.files.get("Plan.md")?.data)).toMatch(/^# Plan\n- \[ \] Party\n {2}- \[ \] Guests\n {2}- \[ \] Cake \\#Bakery @due\(\d{4}-\d{2}-\d{2}\) @id\(t-[a-z0-9]+\)\n- \[ \] Later\n$/);
  });

  it("reads a title edit's new project in the app's shape, refusing an address that names no task (R-3.7.15)", async () => {
    // Review vault-wasm#2: `titleProject` at the WASM boundary, its address decoded and its answer's shape.
    const { vault, storage, client } = await fresh();
    await storage.write("projects/Web/index.md", new TextEncoder().encode("---\ntype: project\ntitle: Website\nkey: web\n---\n# Website\n"));
    await storage.write("Inbox.md", new TextEncoder().encode("# Inbox\n- [ ] Call #errand\n"));
    await client.refresh();
    const task = { vault: "v1", path: "Inbox.md", line: 2, id: null };
    expect(vault.titleProject(task, "Call #Garden")).toEqual({ name: "Garden", key: null, exists: false, token: false });
    expect(vault.titleProject(task, "Call #Website")).toEqual({ name: "Website", key: "web", exists: true, token: false });
    expect(vault.titleProject(task, "Call #errand later")).toBeNull();
    expect(thrown(() => vault.titleProject({ vault: "v1", path: "Gone.md", line: 2, id: null }, "Call #Garden"))).toMatchObject({ code: "notFound" });
  });

  it("refuses a capture under a parent that names no task, or a task of another vault, as notFound (R-3.10.8)", async () => {
    const { storage, client } = await fresh();
    const plan = "# Plan\n- [ ] Party\n";
    await storage.write("Plan.md", new TextEncoder().encode(plan));
    await client.refresh();
    const under = (parent: { vault: string; path: string; line: number; id: string | null }) => client.write((v) => v.capture({ vault: "v1", text: "x", ignored: [], locale: "en-GB", parent }));
    await expect(under({ vault: "v1", path: "Plan.md", line: 9, id: "t-gone" })).rejects.toMatchObject({ code: "notFound" });
    await expect(under({ vault: "v2", path: "Plan.md", line: 2, id: null })).rejects.toMatchObject({ code: "notFound" });
    expect(text(storage.files.get("Plan.md")?.data)).toBe(plan);
  });

  it("makes a saved view from a query, refusing one that does not parse (R-3.10.23)", async () => {
    const { vault, storage, client } = await fresh();
    const made = await client.write((v) => v.applyOps([{ kind: "create_view", name: "Invoices", query: "invoice #work" }]));
    expect(made.result).toMatchObject({ created: "views/Invoices.md" });
    expect(text(storage.files.get("views/Invoices.md")?.data)).toBe("# Invoices\n\n```query\ninvoice #work\n```\n");
    expect((vault.listViews() as { title: string }[]).map((v) => v.title)).toContain("Invoices");
    expect(thrown(() => vault.applyOps([{ kind: "create_view", name: "Bad", query: "due:" }]))).toMatchObject({ code: "invalid" });
  });

  it("bookmarks, lists templates and makes notes and tasks from one in the app's shapes (R-3.3.99, R-3.10.39)", async () => {
    const { vault, storage, client } = await fresh();
    await storage.write("templates/Meeting.md", new TextEncoder().encode("# Meeting\n\nFor {{title}}: {{cursor}}\n- [ ] Send notes @id(t-tmpl)\n"));
    await storage.write("Plan.md", new TextEncoder().encode("# Plan\n"));
    await client.refresh();
    // Beside the eight starter templates a new vault has (R-3.3.3, R-3.1.88).
    expect(vault.templates()).toHaveLength(9);
    expect(vault.templates()).toContainEqual({ vault: expect.any(String) as string, path: "templates/Meeting.md", title: "Meeting" });
    expect(vault.templateText("templates/Meeting.md", "Plan.md")).toEqual({ text: "For Plan: \n- [ ] Send notes\n", cursor: "For Plan: ".length });
    expect(vault.templateText("templates/Meeting.md", null)).toMatchObject({ text: "For : \n- [ ] Send notes\n" });
    expect(thrown(() => vault.templateText("templates/Nope.md", null))).toMatchObject({ code: "notFound", field: "template" });
    // A malformed note to insert into is `invalid`.
    for (const into of ["../x.md", ""]) expect(thrown(() => vault.templateText("templates/Meeting.md", into)), into).toMatchObject({ code: "invalid" });
    // `cursor` is a UTF-8 byte offset, not UTF-16 units.
    await storage.write("templates/Für.md", new TextEncoder().encode("Für {{title}} ✓ {{cursor}}!\n"));
    await client.refresh();
    const prefix = "Für Plan ✓ ";
    expect(vault.templateText("templates/Für.md", "Plan.md")).toEqual({ text: `${prefix}!\n`, cursor: new TextEncoder().encode(prefix).length });
    expect(new TextEncoder().encode(prefix).length).not.toBe(prefix.length);
    await client.write((v) => v.applyOps([{ kind: "create_note", folder: "", name: "Kick-off", template: "templates/Meeting.md" }]));
    expect(text(storage.files.get("Kick-off.md")?.data)).toBe("# Kick-off\n\nFor Kick-off: \n- [ ] Send notes\n");
    await client.write((v) => v.applyOps([{ kind: "add_tasks_from_template", template: "templates/Meeting.md", target: { kind: "note", path: "Plan.md", heading: null } }]));
    expect(text(storage.files.get("Plan.md")?.data)).toBe("# Plan\n- [ ] Send notes\n");
    expect(vault.bookmarks()).toEqual({ vault: expect.any(String) as string, path: "Bookmarks.md", items: [] });
    await client.write((v) => v.applyOps([{ kind: "bookmark", target: { kind: "note", path: "Plan.md" } }]));
    expect(vault.bookmarks()).toMatchObject({
      items: [{ line: 3, link: { kind: "note", syntax: "wiki", target: "Plan", heading: null }, text: null, state: { kind: "note", path: "Plan.md", title: "Plan", heading_found: null } }],
    });
    await client.write((v) => v.applyOps([{ kind: "unbookmark", line: 3, link: { kind: "note", syntax: "wiki", target: "Plan", heading: null } }]));
    expect(text(storage.files.get("Bookmarks.md")?.data)).toBe("# Bookmarks\n\n");
  });

  it("lists procedures, starts one and decides it in the app's shapes (R-3.10.43, R-3.1.78, R-3.1.79)", async () => {
    const { vault, storage, client } = await fresh();
    await storage.write(
      "sops/Onboarding.md",
      new TextEncoder().encode("---\ntype: procedure\ninputs: [client]\n---\n# Onboarding\n- [ ] Pick for {{client}}\n  - [ ] Small → [[#Small]]\n  - [ ] Large → [[#Large]]\n## Small\n- [ ] Small step\n## Large\n- [ ] Large step\n"),
    );
    await client.refresh();
    expect(vault.procedures()).toEqual([{ vault: expect.any(String) as string, path: "sops/Onboarding.md", title: "Onboarding", project: null, inputs: ["client"] }]);
    const started = await client.write((v) =>
      v.applyOps([{ kind: "start_procedure", procedure: "SOPS/onboarding.md", inputs: { client: "Acme" }, target: { kind: "note", path: "Runs.md", heading: null } }]),
    );
    expect(started.result).toMatchObject({ created: "Runs.md" });
    const runs = text(storage.files.get("Runs.md")?.data) ?? "";
    expect(runs).toContain("- [ ] Onboarding: Acme [[Onboarding]] @id(");
    const line = runs.split("\n").findIndex((l) => l.includes("Pick for Acme")) + 1;
    // R-3.10.44: the offered procedures, and a decision's options and run on its panel.
    expect(vault.offeredProcedures(null)).toEqual(vault.procedures());
    expect(vault.getTask({ vault: "v1", path: "Runs.md", line, id: null })).toMatchObject({
      options: [
        { number: 1, label: "Small", section: "Small", ticked: false },
        { number: 2, label: "Large", section: "Large", ticked: false },
      ],
      run: { named: "sops/Onboarding.md", procedure: { path: "sops/Onboarding.md", title: "Onboarding" }, changed: false, pending: [] },
    });
    await client.write((v) => v.applyOps([{ kind: "complete", task: { vault: "v1", path: "Runs.md", line, id: null }, option: "2" }]));
    const decided = text(storage.files.get("Runs.md")?.data);
    expect(decided).toContain("Large step");
    expect(decided).not.toContain("Small step");
    expect(thrown(() => vault.applyOps([{ kind: "start_procedure", procedure: "Runs.md", inputs: {} }]))).toMatchObject({ code: "invalid", field: "procedure" });
    // §Q4 (a): in a project (named by key or title, letter case aside), its own procedures
    // first, then the vault-wide ones; elsewhere its own are left out.
    await storage.write("Web/index.md", new TextEncoder().encode("---\ntype: project\nkey: web\ntitle: Website\n---\n# Website\n"));
    await storage.write("Web/Release.md", new TextEncoder().encode("---\ntype: procedure\n---\n# Release\n- [ ] Tag it\n"));
    await client.refresh();
    const titles = (p: string | null) => (vault.offeredProcedures(p) as { title: string; project: string | null }[]).map((x) => [x.title, x.project]);
    for (const p of ["WEB", "website"]) expect(titles(p), p).toEqual([["Release", "web"], ["Onboarding", null]]);
    expect(titles(null)).toEqual([["Onboarding", null]]);
  });

  it("previews a run without writing, refusing a value as the start does (R-3.10.54)", async () => {
    const { vault, storage, client } = await fresh();
    await storage.write(
      "sops/Onboarding.md",
      new TextEncoder().encode("---\ntype: procedure\ninputs: [client]\n---\n# Onboarding\n- [ ] Call {{client}} @due(+2d)\n- [ ] Pick\n  - [ ] Large → [[#Large]]\n  - [ ] Small\n## Large\n- [ ] Large step for {{client}}\n"),
    );
    await client.refresh();
    // Written changes wait in the mirror until a flush: start from none, so one a preview made shows.
    await vault.flush();
    expect(vault.hasPending()).toBe(false);
    const before = [...storage.files.keys()].map((k) => [k, text(storage.files.get(k)?.data)]);
    const preview = vault.previewRun({ procedure: "sops/Onboarding.md", inputs: { client: "Acme" }, target: null }) as {
      title: string;
      target: unknown;
      steps: { depth: number; title: string; due: string | null; decision: boolean; options: unknown[] }[];
      sections: { name: string; steps: { title: string }[] }[];
    };
    expect(preview.title).toBe("Onboarding: Acme");
    expect(preview.target).toEqual({ kind: "inbox" });
    expect(preview.steps.map((s) => [s.depth, s.title, s.decision])).toEqual([
      [0, "Call Acme", false],
      [0, "Pick", true],
    ]);
    expect(preview.steps[0]?.due).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    expect(preview.steps[1]?.options).toEqual([
      { label: "Large", section: "Large" },
      { label: "Small", section: null },
    ]);
    expect(preview.sections).toEqual([{ name: "Large", steps: [expect.objectContaining({ title: "Large step for Acme", depth: 0 })] }]);
    // An empty value stays `{{client}}`, as the run keeps it.
    expect((vault.previewRun({ procedure: "sops/Onboarding.md", inputs: {} }) as { steps: { title: string }[] }).steps[0]?.title).toBe("Call {{client}}");
    expect(thrown(() => vault.previewRun({ procedure: "sops/Onboarding.md", inputs: { client: "Acme @due(+1d)" } }))).toMatchObject({
      code: "invalid",
      field: "inputs",
      refusal: { kind: "invalidInput", input: "client" },
    });
    expect(vault.hasPending()).toBe(false);
    await vault.flush();
    expect([...storage.files.keys()].map((k) => [k, text(storage.files.get(k)?.data)])).toEqual(before);
    // The refusals the dialog gets for a procedure gone or not one, and for a request that does not decode.
    expect(thrown(() => vault.previewRun({ procedure: "sops/Gone.md" }))).toMatchObject({ code: "notFound" });
    await storage.write("Plain.md", new TextEncoder().encode("# Plain\n- [ ] A task\n"));
    await client.refresh();
    await vault.flush();
    const files = [...storage.files.keys()].map((k) => [k, text(storage.files.get(k)?.data)]);
    expect(thrown(() => vault.previewRun({ procedure: "Plain.md" }))).toMatchObject({ code: "invalid", field: "procedure" });
    expect(thrown(() => vault.previewRun({ procedure: "../x.md" }))).toMatchObject({ code: "invalid" });
    expect(thrown(() => vault.previewRun({ procedure: "sops/Onboarding.md", target: { kind: "nowhere" } }))).toMatchObject({ code: "invalid" });
    expect(vault.hasPending()).toBe(false);
    await vault.flush();
    expect([...storage.files.keys()].map((k) => [k, text(storage.files.get(k)?.data)])).toEqual(files);
  });

  it("adds, reads and lists attachments as bytes (R-3.10.10, R-3.10.11)", async () => {
    const { vault, storage, client } = await fresh();
    await client.flush();
    const bytes = new Uint8Array(70_000).map((_, i) => i % 251);
    const added = await client.write((v) => v.addAttachment("Inbox.md", "Scan 1.png", bytes));
    expect(added.result).toEqual({ path: "attachments/Scan 1.png", link: "![[attachments/Scan 1.png]]" });
    expect(storage.files.get("attachments/Scan 1.png")?.data).toEqual(bytes);
    const read = vault.readFile("attachments/Scan 1.png");
    expect(read).toBeInstanceOf(Uint8Array);
    expect(read).toEqual(bytes);
    // The same bytes again: the file is reused, not copied.
    const again = await client.write((v) => v.addAttachment("Inbox.md", "other.png", bytes));
    expect(again.result).toEqual(added.result);
    const inbox = vault.readNote("Inbox.md") as { hash: string; text: string };
    await client.write((v) =>
      v.applyOps([{ kind: "write_note", vault: "v1", path: "Inbox.md", expected: inbox.hash, text: `${inbox.text}${added.result.link}\n` }]),
    );
    expect(vault.listAttachments("Inbox.md")).toEqual([{ path: "attachments/Scan 1.png", size: 70_000, linkedFrom: ["Inbox.md"] }]);
    expect(vault.listAttachments(null)).toEqual(vault.listAttachments(undefined));
    expect(vault.resolveLink("Inbox.md", { kind: "embed", syntax: "wiki", target: "attachments/Scan 1.png" })).toEqual({ file: "attachments/Scan 1.png" });
    expect(() => vault.readFile("Inbox.md")).toThrow();
    let tooBig: unknown = null;
    try {
      vault.addAttachment("Inbox.md", "big.bin", new Uint8Array(32 * 1024 * 1024 + 1));
    } catch (e) {
      tooBig = e;
    }
    expect(tooBig).toMatchObject({ code: "invalid", field: "bytes" });
    // One file's page (R-3.6.63): its size and the notes linking to it, by title.
    expect(vault.fileInfo("attachments/Scan 1.png")).toEqual({
      path: "attachments/Scan 1.png",
      size: 70_000,
      linkedFrom: [{ vault: "v1", path: "Inbox.md", title: "Inbox" }],
    });
    expect(thrown(() => vault.fileInfo("attachments/none.png"))).toMatchObject({ code: "notFound" });
  });

  it("attaches a file to a task: the bytes copied, its link in the task's Context: list; a missing task refused first (R-3.6.39)", async () => {
    // vault-wasm#1: the JS task address decodes into the core's, the result is `{path, link}`,
    // and a refusal leaves no file.
    const { vault, storage, client } = await fresh();
    await client.flush();
    const inbox = vault.readNote("Inbox.md") as { hash: string; text: string };
    await client.write((v) => v.applyOps([{ kind: "write_note", vault: "v1", path: "Inbox.md", expected: inbox.hash, text: "# Inbox\n\n- [ ] Pay the rent\n" }]));
    const bytes = new Uint8Array([37, 80, 68, 70, 200]);
    const added = await client.write((v) => v.attachToTask({ vault: "v1", path: "Inbox.md", line: 3, id: null }, "receipt.pdf", bytes));
    expect(added.result).toEqual({ path: "attachments/receipt.pdf", link: "[[attachments/receipt.pdf]]" });
    expect(storage.files.get("attachments/receipt.pdf")?.data).toEqual(bytes);
    expect(text(storage.files.get("Inbox.md")?.data)).toMatch(/^# Inbox\n\n- \[ \] Pay the rent @id\([^)]+\)\n {2}Context:\n {4}- \[\[attachments\/receipt\.pdf\]\]\n$/u);
    // A line with no task, and a task in another vault: refused, nothing written.
    expect(thrown(() => vault.attachToTask({ vault: "v1", path: "Inbox.md", line: 1, id: null }, "none.pdf", bytes))).toMatchObject({ code: "notFound" });
    expect(thrown(() => vault.attachToTask({ vault: "v2", path: "Inbox.md", line: 3, id: null }, "none.pdf", bytes))).toMatchObject({ code: "notFound" });
    await client.flush();
    expect(storage.files.has("attachments/none.pdf")).toBe(false);
  });

  it("adds files to a folder as bytes, refusing a taken name, a note's, a hidden one and a large one (R-3.10.26)", async () => {
    const { vault, storage, client } = await fresh();
    await client.flush();
    // Not UTF-8: the bytes arrive as they are.
    const bytes = new Uint8Array([0xff, 0xfe, 0x00, 0x80, 0xc3]);
    const added = await client.write((v) => v.addFile("Docs", "Report.pdf", bytes));
    expect(added.result).toEqual({ path: "Docs/Report.pdf", link: "![[Docs/Report.pdf]]" });
    expect(storage.files.get("Docs/Report.pdf")?.data).toEqual(bytes);
    const top = await client.write((v) => v.addFile("", "top.bin", bytes));
    expect(top.result).toEqual({ path: "top.bin", link: "![[top.bin]]" });
    expect(storage.files.get("top.bin")?.data).toEqual(bytes);
    expect(thrown(() => vault.addFile("Docs", "report.PDF", bytes))).toMatchObject({ code: "conflict" });
    expect(thrown(() => vault.addFile("Docs", "Plan.md", bytes))).toMatchObject({ code: "invalid", field: "file_name" });
    expect(thrown(() => vault.addFile("Docs", ".env", bytes))).toMatchObject({ code: "invalid", field: "file_name" });
    expect(thrown(() => vault.addFile("Docs", "big.bin", new Uint8Array(32 * 1024 * 1024 + 1)))).toMatchObject({ code: "invalid", field: "bytes" });
    expect(storage.files.get("Docs/big.bin")).toBeUndefined();
  });

  it("a flush cut short is replayed after reopening (R-3.12.6)", async () => {
    const storage = new MemoryStorage();
    const wal = new MemoryWal();
    const { vault, client } = await fresh(storage);
    await client.flush();
    // The tab dies during the flush: the storage takes no more writes.
    const write = storage.write.bind(storage);
    let dead = false;
    storage.write = (path, data) => (dead ? Promise.reject(new Error("tab closed")) : write(path, data));
    const crashing = new VaultClient(vault, wal);
    const inbox = vault.readNote("Inbox.md") as { hash: string };
    dead = true;
    await expect(
      crashing.write((v) =>
        v.applyOps([{ kind: "write_note", vault: "v1", path: "Inbox.md", expected: inbox.hash, text: "# Inbox\n\n- [ ] Keep me\n" }]),
      ),
    ).rejects.toMatchObject({ code: "io" });
    expect(text(storage.files.get("Inbox.md")?.data)).not.toContain("Keep me");
    expect(wal.intents.map((i) => i.path)).toEqual(["Inbox.md"]);
    // Reopen from the storage with the same write-ahead log.
    dead = false;
    const reopened = (await wasm.openVault("v1", storage, null)) as WebVault;
    const recovered = new VaultClient(reopened, wal);
    await recovered.recover();
    expect(text(storage.files.get("Inbox.md")?.data)).toBe("# Inbox\n\n- [ ] Keep me\n");
    expect(wal.intents).toEqual([]);
  });
});

// Regression (R-3.12.2): the bytes a flush hands to the storage were a view into the module's
// memory, which Rust may reuse or grow while the storage awaits; WebKit then wrote memory garbage
// into notes. The storage must get its own copy of exactly the bytes.
describe("the bytes a flush writes", () => {
  class LateStorage extends MemoryStorage {
    readonly views: boolean[] = [];
    override async write(path: string, data: Uint8Array): Promise<void> {
      this.views.push(data.buffer === memory.buffer);
      // Like DirectoryStorage: the bytes are used only after an await.
      await new Promise((resolve) => setTimeout(resolve, 0));
      await super.write(path, data);
    }
    override async append(path: string, data: Uint8Array): Promise<void> {
      this.views.push(data.buffer === memory.buffer);
      await new Promise((resolve) => setTimeout(resolve, 0));
      await super.append(path, data);
    }
  }

  it("are the storage's own, so a storage that awaits first still writes the right text", async () => {
    const storage = new LateStorage();
    const { vault, client } = await fresh(storage);
    await client.flush();
    const inbox = vault.readNote("Inbox.md") as { hash: string };
    const body = "# Inbox\n\n- [ ] Call Bob @p(high)\n";
    await client.write((v) => v.applyOps([{ kind: "write_note", vault: "v1", path: "Inbox.md", expected: inbox.hash, text: body }]));
    expect(storage.views.length).toBeGreaterThan(0);
    expect(storage.views.every((isView) => !isView)).toBe(true);
    expect(text(storage.files.get("Inbox.md")?.data)).toBe(body);
  });

  it("merges open vaults' answers with the core's rules (vault_core::session::merge)", () => {
    const entry = (at: string) => ({ id: "c-000000000000000000000a", vault: "v", actor: "app", at, op: "modify", paths: [], undoable: true, reviewed: true });
    const merged = wasm.mergeHistory([[entry("2026-11-25T10:00:05.12Z"), entry("2026-11-25T10:00:05Z")], [entry("2026-11-25T10:00:05.1234Z")]], 2) as { at: string }[];
    // By time, not by text: as text, "05Z" and "05.12Z" would sort after "05.1234Z".
    expect(merged.map((e) => e.at)).toEqual(["2026-11-25T10:00:05.1234Z", "2026-11-25T10:00:05.12Z"]);
    // R-3.2.29: ranked answers merge by score, totals add up, cut to the limit.
    const hit = (vault: string, score: number, path = "a.md") => ({ kind: "note", vault, path, line: 1, title: "A", snippet: "", highlights: [], score, task: null });
    const search = wasm.mergeSearchResults(
      [
        { hits: [hit("v1", 1), hit("v1", 0.5)], total: 2, words: ["a"], filter: null },
        { hits: [hit("v2", 2)], total: 1, words: ["a"], filter: null },
      ],
      2,
    ) as { hits: { vault: string; score: number }[]; total: number };
    expect(search.total).toBe(3);
    expect(search.hits.map((h) => `${h.vault}:${h.score}`)).toEqual(["v2:2", "v1:1"]);
    // R-3.10.5: equal scores, as the web build gives every hit, keep the vaults' order and each
    // vault's own order (not the paths' order), then are cut.
    const ties = wasm.mergeSearchResults(
      [
        { hits: [hit("v2", 0, "z.md"), hit("v2", 0, "y.md")], total: 2, words: ["a"], filter: null },
        { hits: [hit("v1", 0, "a.md")], total: 1, words: ["a"], filter: null },
      ],
      2,
    ) as { hits: { vault: string; path: string }[]; total: number };
    expect(ties.total).toBe(3);
    expect(ties.hits.map((h) => `${h.vault}:${h.path}`)).toEqual(["v2:z.md", "v2:y.md"]);
    expect(wasm.mergeAssignees([["sam", "ann"], ["sam"]])).toEqual(["ann", "sam"]);
    // R-3.6.31: a vault whose query fails is listed beside the other vaults' tasks.
    const failing = { ok: false, error: { kind: "unknown_key", start: 0, end: 1 } };
    // Each vault's answer goes in as JSON text (queryTasksText), R-3.6.154.
    const text = (v: unknown) => JSON.stringify(v);
    expect(wasm.mergeTaskResults(["a", "b"], [text({ ok: true, tasks: [], group: "due" }), text(failing)])).toEqual({
      ok: true,
      tasks: [],
      group: "due",
      // R-3.10.18: whether the first list's query fixes a status, always present.
      status_fixed: false,
      defaults: null,
      failed: [{ vault: "b", error: failing.error }],
    });
    expect(wasm.mergeTaskResults(["b"], [text(failing)])).toMatchObject({ ok: false });
    expect(thrown(() => wasm.mergeTaskResults(["a", "b"], [text(failing)]))).toMatchObject({ code: "invalid" });
    expect(thrown(() => wasm.mergeTaskResults(["a"], ["{"]))).toMatchObject({ code: "invalid" });
  });

  it("gives a task list as JSON text that merges to the same rows (R-3.6.31, R-3.6.154)", async () => {
    const { vault: one } = await fresh();
    const two = (await wasm.openVault("v2", new MemoryStorage(), { init: { name: "Two", timezone: "UTC" } })) as WebVault;
    for (const [v, id, title] of [[one, "v1", "From one"], [two, "v2", "From two"]] as const) {
      v.applyOps([{ kind: "write_note", vault: id, path: "Tasks.md", expected: null, text: `# Tasks\n\n- [ ] ${title}\n` }]);
    }
    const today = { kind: "query", text: "is:open" };
    const asText = one.queryTasksText(today, "open", null);
    expect(JSON.parse(asText)).toEqual(one.queryTasks(today, "open", null));
    const a = one.queryTasks(today, "open", null) as { tasks: unknown[] };
    const b = two.queryTasks(today, "open", null) as { tasks: unknown[] };
    const merged = wasm.mergeTaskResults(["v1", "v2"], [asText, two.queryTasksText(today, "open", null)]) as { ok: boolean; tasks: unknown[] };
    expect(merged.ok).toBe(true);
    expect(merged.tasks).toEqual([...a.tasks, ...b.tasks]);
    expect(merged.tasks.length).toBeGreaterThan(0);
  });
  it("parses unsaved text as readNote does (R-3.6.49)", async () => {
    const { vault } = await fresh();
    const inbox = vault.readNote("Inbox.md") as { text: string; parsed: unknown };
    expect(wasm.parseNote("Inbox.md", inbox.text)).toEqual(inbox.parsed);
    const parsed = wasm.parseNote("a.md", "**b** `c`\n") as { inline_styles: { kind: string }[] };
    expect(parsed.inline_styles.map((s) => s.kind)).toEqual(["strong", "code"]);
    // R-3.1.69: a table comes across with its rows, cells and alignments.
    const table = wasm.parseNote("a.md", "| a | b |\n|:-:|--:|\n| c \\| | d |\n") as {
      blocks: { kind: string; table: { alignments: string[]; rows: { cells: { start: number; end: number }[] }[]; escapes: unknown[] } }[];
    };
    expect(table.blocks[0]?.kind).toBe("table");
    expect(table.blocks[0]?.table.alignments).toEqual(["center", "right"]);
    expect(table.blocks[0]?.table.rows[1]?.cells[0]).toEqual({ start: 22, end: 26 });
    expect(table.blocks[0]?.table.escapes).toEqual([{ start: 24, end: 25 }]);
    expect(thrown(() => wasm.parseNote("../a.md", ""))).toMatchObject({ code: "invalid" });
  });
  it("checks a procedure being written, null for any other note (R-3.10.52)", () => {
    expect(wasm.procedureCheck("a.md", "# A\n- [ ] B → [[#Gone]]\n")).toBeNull();
    const text = "---\ntype: procedure\ninputs: [client]\n---\n# P\n- [ ] Ask {{client}} and {{owner}}\n- [ ] Pick\n  - [ ] Yes → [[#Contract]]\n";
    expect(wasm.procedureCheck("procedures/P.md", text)).toEqual({
      inputs: ["client"],
      steps: 2,
      sections: [],
      decisions: 1,
      problems: [
        { code: "procedure-unknown-input", severity: "warning", line: 6, name: "owner" },
        { code: "procedure-missing-section", severity: "error", line: 8, name: "Contract" },
      ],
    });
    expect(thrown(() => wasm.procedureCheck("../a.md", text))).toMatchObject({ code: "invalid" });
  });
  it("writes the \"/\" menu's procedure items, refusing a name that can be no input (R-3.10.53)", () => {
    const text = "---\ntype: procedure\n---\n# P\n\n";
    expect(wasm.editProcedure(text, 5, { kind: "section" })).toEqual({
      changes: [{ span: { start: 28, end: 28 }, insert: "## \n- [ ] " }],
      selection: { start: 31, end: 31 },
    });
    expect(wasm.editProcedure(text, 5, { kind: "input", name: "client", column: 0 })).toEqual({
      changes: [
        { span: { start: 20, end: 20 }, insert: "inputs: [client]\n" },
        { span: { start: 28, end: 28 }, insert: "{{client}}" },
      ],
      selection: { start: 55, end: 55 },
    });
    expect(wasm.editProcedure(text, 5, { kind: "decision", question: "Q?", yes: "Yes", no: "No", section: "New section" })).toEqual({
      changes: [
        { span: { start: 28, end: 28 }, insert: "- [ ] Q?\n  - [ ] Yes → [[#New section]]\n  - [ ] No" },
        { span: { start: 29, end: 29 }, insert: "\n## New section\n- [ ] …\n" },
      ],
      selection: { start: 34, end: 36 },
    });
    expect(thrown(() => wasm.editProcedure(text, 5, { kind: "input", name: "date", column: 0 }))).toMatchObject({
      code: "invalid",
      refusal: { kind: "inputName", reason: "variable" },
    });
    expect(thrown(() => wasm.editProcedure("# P\n", 1, { kind: "section" }))).toMatchObject({ code: "invalid" });
    // `column` goes in and spans and the selection come out as UTF-8 bytes (the editor maps them
    // with OffsetMap), not UTF-16 units: a multibyte prefix makes the two differ.
    const line = "Prüfung 🙂 ";
    const bytes = new TextEncoder().encode(line).length;
    expect(bytes).toBe(14);
    expect(line.length).toBe(11);
    const multi = `---\ntype: procedure\n---\n# P\n${line}\n`;
    expect(wasm.editProcedure(multi, 5, { kind: "input", name: "client", column: bytes })).toEqual({
      changes: [
        { span: { start: 20, end: 20 }, insert: "inputs: [client]\n" },
        { span: { start: 42, end: 42 }, insert: "{{client}}" },
      ],
      selection: { start: 69, end: 69 },
    });
    // The UTF-16 length lands inside the emoji's bytes: no place in the line.
    expect(thrown(() => wasm.editProcedure(multi, 5, { kind: "input", name: "client", column: line.length }))).toMatchObject({
      code: "invalid",
    });
    const heading = "---\ntype: procedure\n---\n# Prüfung 🙂\n\n";
    expect(wasm.editProcedure(heading, 5, { kind: "decision", question: "Q?", yes: "Yes", no: "No", section: "New section" })).toMatchObject({
      changes: [{ span: { start: 40, end: 40 } }, { span: { start: 41, end: 41 } }],
      selection: { start: 46, end: 48 },
    });
  });
  it("edits a table and writes a new one through the core's table ops (R-3.1.69)", () => {
    const text = "| a | b |\n|---|---|\n| c | d |\n";
    expect(wasm.editTable(text, 1, { kind: "set_cell", row: 1, col: 0, text: "x|y" })).toEqual({
      span: { start: 20, end: 30 },
      insert: "| x\\|y | d |\n",
      caret: { row: 1, col: 0 },
    });
    // The span counts UTF-8 bytes (the editor maps it with OffsetMap), not UTF-16 units: a
    // multibyte prefix makes the two differ.
    const pre = "Für ✓\n\n";
    const after = wasm.editTable(pre + text, 3, { kind: "set_cell", row: 1, col: 0, text: "x" }) as { span: { start: number } };
    expect(new TextEncoder().encode(pre).length).not.toBe(pre.length);
    expect(after.span.start).toBe(new TextEncoder().encode(pre).length + 20);
    expect(wasm.editTable(text, 1, { kind: "align", col: 1, alignment: "right" })).toMatchObject({ insert: "|---|--:|\n" });
    expect(wasm.editTable(text, 1, { kind: "tidy" })).toMatchObject({ span: { start: 0, end: 30 }, caret: { row: 0, col: 0 } });
    expect(thrown(() => wasm.editTable(text, 2, { kind: "tidy" }))).toMatchObject({ code: "invalid" });
    expect(thrown(() => wasm.editTable(text, 1, { kind: "delete_row", row: 0 }))).toMatchObject({ code: "invalid" });
    expect(thrown(() => wasm.editTable(text, 1, { kind: "nope" }))).toMatchObject({ code: "invalid" });
    expect(wasm.newTable(2, 2)).toBe("|     |     |\n| --- | --- |\n|     |     |");
    expect(thrown(() => wasm.newTable(0, 1))).toMatchObject({ code: "invalid" });
  });
  it("keeps the adapters' vault folder in step with the core's, and a new vault has only that one", async () => {
    expect(wasm.vaultDir()).toBe(VAULT_DIR);
    const { vault, storage } = await fresh();
    await vault.flush();
    // The rename (docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md): every hidden
    // top-level folder a new vault gets (holding a file, or made empty with `createFolder`) is the one
    // the core names, nothing under an older name.
    const hidden = new Set([...storage.files.keys(), ...storage.folders].map((p) => p.split("/")[0]).filter((s) => s?.startsWith(".")));
    expect([...hidden]).toEqual([VAULT_DIR]);
  });
  it("gives the capture grammar's numeric date order, the one capture reads without date_order (R-3.7.12)", async () => {
    const { vault } = await fresh();
    expect(wasm.captureDateOrder("en-GB")).toBe("dmy");
    expect(wasm.captureDateOrder("en-US")).toBe("mdy");
    expect(thrown(() => wasm.captureDateOrder("sv"))).toMatchObject({ code: "invalid" });
    for (const locale of ["en-GB", "en-US"]) {
      const due = (order: string | null) => (vault.capturePreview("Pay rent 03/04/2027", [], locale, order as never) as { due: string }).due;
      expect(due(wasm.captureDateOrder(locale) as string)).toEqual(due(null));
    }
  });
  it("checks a note for the agent as the core writes it, without a vault (R-3.6.85)", () => {
    expect(wasm.contextText("- Ask Sam ")).toEqual({ kind: "text", text: "Ask Sam" });
    expect(wasm.contextText("-")).toEqual({ kind: "empty" });
    expect(wasm.contextText("[[Budget]] has the numbers")).toEqual({ kind: "link" });
    expect(wasm.contextText("> a quote")).toEqual({ kind: "markdown" });
    expect(wasm.contextText("two\nlines")).toEqual({ kind: "line_break" });
  });
});

describe("PDF text in the web build (R-3.2.48)", () => {
  const corpus = (name: string) => new Uint8Array(readFileSync(fileURLToPath(new URL(`../../../vault-core/tests/pdf/${name}`, import.meta.url))));
  const pdfPkg = fileURLToPath(new URL("../../../pdf-wasm/pkg/", import.meta.url));

  it("reads a PDF with the extractor's own module and makes its pages searchable through the core's entry rules", async () => {
    // The worker's module: the core's extractor alone, answering in the helper's lines.
    if (!existsSync(`${pdfPkg}pdf_wasm_bg.wasm`)) throw new Error(`build the package first: ${pdfPkg} is missing`);
    const pdf = (await import("../../../pdf-wasm/pkg/pdf_wasm.js")) as typeof import("../../../pdf-wasm/pkg/pdf_wasm.js");
    pdf.initSync({ module: readFileSync(`${pdfPkg}pdf_wasm_bg.wasm`) });
    const bytes = corpus("simple.pdf");
    const doc = pdf.openPdf(bytes);
    const lines = [doc.openLine(), ...[1, 2, 3].map((p) => doc.page(p)), doc.doneLine()];
    expect(thrown(() => pdf.openPdf(corpus("encrypted-user.pdf")))).toBe('{"state":"encrypted"}');

    const { vault, storage, client } = await fresh();
    await vault.flush();
    storage.files.set("docs/contract.pdf", { data: bytes, modified: 1 });
    await client.refresh();
    const plan = vault.pdfPlan() as { items: { path: string; len: number }[] };
    expect(plan).toEqual({ items: [{ path: "docs/contract.pdf", len: bytes.length, hash: null }] });
    const hash = wasm.contentHash(bytes);
    expect(hash).toMatch(/^[0-9a-f]{64}$/);
    const jobs = vault.pdfRecord([{ path: "docs/contract.pdf", hash, len: bytes.length }], false) as { path: string; hash: string }[];
    expect(jobs).toEqual([{ path: "docs/contract.pdf", len: bytes.length, hash }]);
    let entry = wasm.pdfEntryNew() as { state: string; next: number };
    for (const line of lines) entry = wasm.pdfEntryApply(entry, line) as typeof entry;
    expect(entry).toMatchObject({ state: "done", next: 4, pages: 3 });
    vault.pdfTakeIn(hash, entry);
    // The web build matches each word as a prefix (R-3.2.29): the page is found with its page.
    const found = vault.search({ text: "zeb", kind: "files" }) as { hits: { kind: string; path: string; page: number; snippet: string }[] };
    expect(found.hits).toMatchObject([{ kind: "file", path: "docs/contract.pdf", page: 3, snippet: "Page three: the zebra crossing contract." }]);
    const status = vault.searchIndexStatus(null) as { pdfs: { total: number; done: number; pages: number } };
    expect(status.pdfs).toMatchObject({ total: 1, done: 1, pages: 3 });
    // A page skipped while open, a document too large before it opened.
    const skipped = wasm.pdfEntrySkip(wasm.pdfEntryApply(wasm.pdfEntryNew(), '{"open":true,"pages":2}'), "memory", true) as { skipped: unknown[]; next: number };
    expect(skipped).toMatchObject({ next: 2, skipped: [{ page: 1, reason: "memory" }] });
    expect(wasm.pdfEntrySkip(wasm.pdfEntryNew(), "time", false)).toMatchObject({ state: "too-large" });
    expect(wasm.pdfEntrySkip(wasm.pdfEntryNew(), "memory", false)).toMatchObject({ state: "too-large" });
    // A crash before the document opened: unreadable, by the core's rule as on the desktop.
    expect(wasm.pdfEntrySkip(wasm.pdfEntryNew(), "crash", false)).toMatchObject({ state: "unreadable" });
    expect(thrown(() => wasm.pdfEntrySkip(wasm.pdfEntryNew(), "boredom", true))).toMatchObject({ code: "invalid" });
    // A line that is not one changes nothing; what is not an entry is refused as invalid.
    expect(wasm.pdfEntryApply(entry, "not json")).toEqual(entry);
    expect(thrown(() => wasm.pdfEntryApply({}, '{"open":true,"pages":2}'))).toMatchObject({ code: "invalid" });
    expect(thrown(() => vault.pdfTakeIn(hash, {}))).toMatchObject({ code: "invalid" });
    // An entry of another extractor or cache version, or no entry at all, is not current: read again.
    expect(wasm.pdfEntryCurrent(entry)).toBe(true);
    expect(wasm.pdfEntryCurrent({ ...entry, extractor: "lopdf 0.1.0 + allmend walk 0" })).toBe(false);
    expect(wasm.pdfEntryCurrent({ ...entry, version: 0 })).toBe(false);
    expect(wasm.pdfEntryCurrent({ state: "done" })).toBe(false);
    // A page cut short at the page's text cap is read and listed as skipped (R-3.2.48;
    // review question delta1#3, assumed 2026-12-02, not confirmed).
    const opened = wasm.pdfEntryApply(wasm.pdfEntryNew(), '{"open":true,"pages":1}');
    expect(wasm.pdfEntryApply(opened, '{"page":1,"text":"zebra","cut":true}')).toMatchObject({
      state: "done",
      read: [{ page: 1, text: "zebra" }],
      skipped: [{ page: 1, reason: "too-much-text" }],
    });
    // "Read PDFs again" (PDF reading is always on: no switch, §Q8 (b)).
    vault.setPdfScanning(true);
    expect(vault.searchIndexStatus(null)).toMatchObject({ scanning: true });
    expect(vault.readPdfsAgain()).toBe(1);
  });
});
