// SPDX-License-Identifier: AGPL-3.0-or-later
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ContentHash, CoreEvent, NotePath, VaultId } from "./types";
import { createWasmCore, REFRESH_MS, type ClientLike } from "./wasm";
import type { PdfEntry } from "./pdfScan";
import { fakeModule } from "../test/fakeWasm";
import { BROWSER_VAULT, downloadUnfinished, markDownload, registerFolder, serverVaultKey, serverVaultOf } from "./webStorage";
import fc from "fast-check";
import { MemoryStorage } from "@vault-wasm/js/src/storage";
import type { CoreSide, WebSync } from "./webSync";
import type { WebServer } from "./webServer";

afterEach(() => {
  vi.useRealTimers();
  // Each test starts with no remembered vault, whatever ran before it.
  window.localStorage.clear();
});

const all = { kind: "all" } as const;

/** A web core over a fake module made with `options`, the browser vault open, its events recorded. */
async function watched(options: Parameters<typeof fakeModule>[0]) {
  const fake = fakeModule(options);
  const core = createWasmCore(() => Promise.resolve(fake.module));
  const events: CoreEvent[] = [];
  const stop = core.subscribe((e) => events.push(e));
  const v = (await core.openVault(BROWSER_VAULT)).id;
  return { fake, core, events, stop, v };
}

/** On fake timers, the browser vault open in a core whose every refresh finds `Inbox.md`
 * changed outside the tab; the events the core emits. */
async function browserVaultWithOutsideChange(): Promise<CoreEvent[]> {
  vi.useFakeTimers();
  const fake = fakeModule({ changed: ["Inbox.md"] });
  const core = createWasmCore(() => Promise.resolve(fake.module));
  const events: CoreEvent[] = [];
  core.subscribe((e) => events.push(e));
  await core.openVault(BROWSER_VAULT);
  return events;
}

describe("R-3.6.29: the web core over vault-wasm", () => {
  it("has no vault until one is opened, then keeps the browser vault for the next visit", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    expect(await core.listVaults()).toEqual([]);
    const summary = await core.openVault(BROWSER_VAULT);
    expect(summary.id).toBe("browser");
    // A new vault is in UTC, as `allmend init` makes it (R-3.3.4; was the browser's zone before
    // docs/decisions/2026-11-27-new-vaults-are-in-utc-and-the-app-shows-the-device-s-time-zo.md).
    expect(fake.opened[0]).toEqual({ id: "browser", storage: { opfs: "browser" }, init: { init: { name: "Vault", timezone: "UTC" } } });
    expect(window.localStorage.getItem("web-vault")).toBe("browser");
    // A new page opens it by itself.
    const next = createWasmCore(() => Promise.resolve(fakeModule().module));
    expect((await next.listVaults()).map((v) => v.id)).toEqual(["browser"]);
    await next.closeVault("browser" as VaultId);
    expect(window.localStorage.getItem("web-vault")).toBeNull();
    await expect(next.closeVault("browser" as VaultId)).rejects.toMatchObject({ code: "notFound" });
  });

  it("R-3.6.33: the web has no remembered folder that is out of reach", async () => {
    const core = createWasmCore(() => Promise.resolve(fakeModule().module));
    expect(await core.listUnavailableVaults()).toEqual([]);
    await expect(core.retryVault("/x")).rejects.toMatchObject({ code: "notFound" });
    await expect(core.forgetVault("/x")).rejects.toMatchObject({ code: "notFound" });
  });

  it("R-3.6.149: says whether a picked folder is a vault without taking it, and keeps no recent folder", async () => {
    const core = createWasmCore(() => Promise.resolve(fakeModule().module));
    const plain = new MemoryStorage();
    await plain.write("Notes.md", new TextEncoder().encode("# Notes\n"));
    const vault = new MemoryStorage();
    await vault.write(".allmend/config.toml", new TextEncoder().encode('name = "Notes"\n'));
    const plainKey = registerFolder("Plain", plain);
    expect(await core.folderKind(plainKey)).toBe("new");
    expect(await core.folderKind(registerFolder("Notes", vault))).toBe("vault");
    expect(await core.folderKind(BROWSER_VAULT)).toBe("vault");
    await expect(core.folderKind("folder:none#99")).rejects.toMatchObject({ code: "notFound" });
    // Asking took nothing: the folder still opens by its key, and nothing was written to it.
    expect(plain.files.has(".allmend/config.toml")).toBe(false);
    expect((await core.openVault(plainKey)).id).toBe(plainKey);
    // The web's picker can't open a folder again without asking (R-3.6.29): no "Open recent".
    expect(await core.listRecentVaults()).toEqual([]);
    await expect(core.openRecentVault("/x")).rejects.toMatchObject({ code: "notFound" });
    await expect(core.clearRecentVaults()).resolves.toBeUndefined();
  });

  it("opens a picked folder by the key the platform registered, once", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const key = registerFolder("Notes", { picked: true });
    expect((await core.openVault(key)).id).toBe(key);
    expect(fake.opened[0]?.storage).toEqual({ picked: true });
    expect(fake.opened[0]?.init).toEqual({ init: { name: "Notes", timezone: "UTC" } });
    await expect(core.openVault(key)).rejects.toMatchObject({ code: "notFound" });
  });

  it("R-3.1.65, R-3.3.3, R-3.6.149: gives a vault it creates the statuses, the starter templates' locale and whether it gets them, as the open names", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    await core.openVault(BROWSER_VAULT, { statuses: ["En cours", "Bloquée", "En attente"], locale: "fr-FR", starters: true });
    expect(fake.opened[0]?.init).toEqual({ init: { name: "Vault", timezone: "UTC", statuses: ["En cours", "Bloquée", "En attente"], locale: "fr-FR", starters: true } });
    await core.openVault(registerFolder("Bare", { folderId: "id-bare" }), { statuses: ["En cours"], locale: "fr-FR", starters: false });
    expect(fake.opened[1]?.init).toEqual({ init: { name: "Bare", timezone: "UTC", statuses: ["En cours"], locale: "fr-FR", starters: false } });
  });

  it("opens the same folder picked twice once: one session, one write-ahead copy (E13)", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const first = await core.openVault(registerFolder("Notes", { folderId: "id-notes" }));
    const again = await core.openVault(registerFolder("Notes", { folderId: "id-notes" }));
    expect(again.id).toBe(first.id);
    expect(fake.opened).toHaveLength(1);
    expect(fake.wals).toEqual(["folder:id-notes"]);
    expect(await core.listVaults()).toHaveLength(1);
  });

  it("keys each picked folder's write-ahead copy by the folder's own id, never by the page's key (R-3.12.6)", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const a = registerFolder("A", { folderId: "id-a" });
    const b = registerFolder("B", { folderId: "id-b" });
    await core.openVault(a);
    await core.openVault(b);
    await core.openVault(BROWSER_VAULT);
    expect(fake.wals).toEqual(["folder:id-a", "folder:id-b", "browser"]);
    // The folder's name names a new vault.
    expect(fake.opened.map((o) => (o.init as { init: { name: string } }).init.name)).toEqual(["A", "B", "Vault"]);
  });

  it("forgets the browser vault only when the browser vault is closed (R-3.6.29)", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    await core.openVault(BROWSER_VAULT);
    const folder = (await core.openVault(registerFolder("Notes", { folderId: "n" }))).id;
    await core.closeVault(folder);
    expect(window.localStorage.getItem("web-vault")).toBe("browser");
    await core.closeVault(BROWSER_VAULT as VaultId);
    expect(window.localStorage.getItem("web-vault")).toBeNull();
  });

  it("reports the conflicts a failed write or refresh found (R-3.12.2)", async () => {
    vi.useFakeTimers();
    const failure = { code: "io", message: "quota", conflicts: ["Inbox.md"] };
    const fake = fakeModule({ failWith: failure });
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const events: CoreEvent[] = [];
    core.subscribe((e) => events.push(e));
    const v = (await core.openVault(BROWSER_VAULT)).id;
    await expect(core.applyOps(v, [])).rejects.toMatchObject({ code: "io" });
    expect(events).toEqual([{ kind: "vaultChanged", vault: v, paths: ["Inbox.md"] }]);
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    expect(events).toHaveLength(2);
  });

  it("passes a list's status choice to each vault, null when the list has none (R-3.6.45)", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    await core.openVault(BROWSER_VAULT);
    const seen: unknown[] = [];
    const vault = fake.vaults[0];
    if (vault === undefined) throw new Error("no vault opened");
    vault.queryTasks = (_query, status, assign) => {
      seen.push([status, assign]);
      return { ok: true, tasks: [] };
    };
    await core.queryTasks(all, { kind: "builtin", view: "today" }, "all");
    await core.queryTasks(all, { kind: "builtin", view: "today" });
    // R-3.6.68: the "Assigned to" choice goes along; none is null.
    await core.queryTasks(all, { kind: "builtin", view: "today" }, "open", "none");
    expect(seen).toEqual([
      ["all", null],
      [null, null],
      ["open", "none"],
    ]);
  });

  it("passes the status and assign choices to every vault as JSON text when several are open (R-3.6.45, R-3.6.68, R-3.6.154)", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    await core.openVault(BROWSER_VAULT);
    await core.openVault(registerFolder("Notes", { folderId: "n" }));
    expect(fake.vaults).toHaveLength(2);
    const seen: unknown[] = [];
    for (const vault of fake.vaults) {
      vault.queryTasks = (_query, status, assign) => {
        seen.push([status, assign]);
        return { ok: true, tasks: [] };
      };
      vault.calls.length = 0;
    }
    await core.queryTasks(all, { kind: "builtin", view: "today" }, "all");
    await core.queryTasks(all, { kind: "builtin", view: "today" }, "open", "none");
    expect(seen).toEqual([
      ["all", null],
      ["all", null],
      ["open", "none"],
      ["open", "none"],
    ]);
    // Each vault answered as JSON text, never as objects read back one by one.
    for (const vault of fake.vaults) expect(vault.calls).toEqual(["queryTasksText", "queryTasksText"]);
  });

  it("hands one vault's task list back as it is, without merging it in WebAssembly (R-3.6.154)", async () => {
    const fake = fakeModule();
    const merged = vi.spyOn(fake.module.merge, "taskResults");
    const core = createWasmCore(() => Promise.resolve(fake.module));
    await core.openVault(BROWSER_VAULT);
    const vault = fake.vaults[0];
    if (vault === undefined) throw new Error("no vault opened");
    const answer = { ok: true, tasks: [{ title: "b" }, { title: "a" }], group: "project" };
    vault.queryTasks = () => answer;
    expect(await core.queryTasks(all, { kind: "builtin", view: "today" })).toEqual(answer);
    expect(merged).not.toHaveBeenCalled();
    // A list that failed is still the merge's to say (it names the vault).
    vault.queryTasks = () => ({ ok: false, error: { kind: "unknownKey" } });
    await core.queryTasks(all, { kind: "builtin", view: "today" });
    expect(merged).toHaveBeenCalledTimes(1);
  });

  it("maps every read to the vault, across the scope", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    await expect(core.capturePreview("x", [], "en-US")).rejects.toMatchObject({ code: "unavailable" });
    const v = (await core.openVault(BROWSER_VAULT)).id;
    const scope = { kind: "vault", vault: v } as const;
    expect(await core.queryTasks(all, { kind: "builtin", view: "today" })).toEqual({ ok: true, tasks: [{ title: "browser task" }] });
    expect(await core.queryTasks(scope, { kind: "query", text: "bad:" })).toMatchObject({ ok: false });
    expect(await core.listProjects(all)).toEqual([{ key: "p" }]);
    expect(await core.listNotes(all)).toEqual([{ path: "a.md" }]);
    // R-3.6.54: the vaults' first notes together are cut to the limit too.
    expect(await core.listNotes(all, 0)).toEqual([]);
    expect(await core.listViews(all)).toEqual([]);
    expect(await core.listAssignees(all)).toEqual(["mia", "sam"]);
    // R-3.10.33: each vault's agents, one entry per vault.
    expect(await core.listAgents(all)).toEqual([{ vault: v, name: "claude" }]);
    expect(await core.readNote(v, "a.md" as NotePath)).toEqual({ text: "a.md" });
    // R-3.6.49: the module's parse, which needs no vault.
    expect(await core.parseNote("a.md" as NotePath, "# A\n")).toEqual({ path: "a.md", text: "# A\n" });
    // R-3.10.52: the module's procedure check, which needs no vault either.
    expect(await core.procedureCheck("p.md" as NotePath, "# P\n")).toEqual({ check: "p.md", text: "# P\n" });
    // R-3.10.53: the module's "/" procedure items, which need no vault; the op goes as it is.
    expect(await core.editProcedure("# P\n", 2, { kind: "input", name: "client", column: 0 })).toEqual({
      text: "# P\n",
      line: 2,
      op: { kind: "input", name: "client", column: 0 },
    });
    // R-3.1.69: the module's table ops, which need no vault either; the op goes as it is.
    expect(await core.editTable("| a |\n|---|\n", 1, { kind: "align", col: 0, alignment: "right" })).toEqual({
      text: "| a |\n|---|\n",
      tableLine: 1,
      op: { kind: "align", col: 0, alignment: "right" },
    });
    expect(await core.newTable(3, 2)).toBe("3x2");
    // R-3.7.12: the module's grammar order, which needs no vault either.
    expect(await core.captureDateOrder("en-US")).toBe("mdy");
    // R-3.6.85: the module's verdict on a note for the agent, which needs no vault either.
    expect(await core.contextText("- Ask Sam")).toEqual({ kind: "text", text: "Ask Sam" });
    expect(await core.backlinks(v, "a.md" as NotePath)).toEqual([]);
    // R-3.10.47: the insights requests go to the vault's module as they are.
    expect(await core.graph(v, { centre: "a.md" as NotePath })).toEqual({ nodes: [], edges: [], truncated: false, clustered: false, matched: 0, request: { centre: "a.md" } });
    expect(await core.noteHealth(v, { kind: "hubs" })).toEqual({ kind: "hubs", items: [], next: null });
    expect(await core.stats(v, { kind: "notes" })).toEqual({ kind: "notes" });
    // Every field of a request reaches the module unchanged: the cursor of Show more, the
    // Untouched months, the Tasks tab's project and the People tab's actor (R-3.6.128).
    const untouched = { kind: "untouched", limit: 10, cursor: "a.md", months: 3 } as const;
    const tasks = { kind: "tasks", days: 7, project: "web" } as const;
    const actors = { kind: "actors", days: 90, actor: "agent:claude" } as const;
    expect(await core.noteHealth(v, untouched)).toMatchObject({ kind: "untouched" });
    expect(await core.stats(v, tasks)).toEqual({ kind: "tasks" });
    expect(await core.stats(v, actors)).toEqual({ kind: "actors" });
    expect(fake.vaults[0]?.calls).toEqual(expect.arrayContaining([`noteHealth ${JSON.stringify(untouched)}`, `stats ${JSON.stringify(tasks)}`, `stats ${JSON.stringify(actors)}`]));
    expect(await core.resolveLink(v, "a.md" as NotePath, { kind: "note", syntax: "wiki", target: "b" })).toEqual({ note: "a.md>b" });
    expect(await core.suggest(all, "x", ["notes"])).toEqual([{ label: "x" }]);
    // R-3.2.24: the note a link is written in reaches its vault's module, which leaves it out of
    // the notes; with every vault in scope it names no one note, and is refused as on the desktop.
    expect(await core.suggest(scope, "x", ["notes"], "a.md" as NotePath)).toEqual([{ label: "x" }]);
    expect(fake.vaults[0]?.calls).toEqual(expect.arrayContaining(["suggest null", "suggest a.md"]));
    await expect(core.suggest(all, "x", ["notes"], "a.md" as NotePath)).rejects.toMatchObject({ code: "invalid" });
    // A limit reaches each vault's module, and the vaults' lists one after another are cut to it.
    const every = await core.suggest(all, "x", ["notes"]);
    expect(await core.suggest(all, "x", ["notes"], null, 1)).toEqual(every.slice(0, 1));
    expect(fake.vaults[0]?.calls).toEqual(expect.arrayContaining(["suggest null 1"]));
    // R-3.6.23: the unreviewed changes are counted by each vault's module and summed.
    expect(await core.historyUnreviewedCount(all)).toBe(2 * fake.vaults.length);
    expect(await core.historyUnreviewedCount(scope)).toBe(2);
    // R-3.2.29: each vault's ranked answer goes to the core's merge with the request's limit.
    expect(await core.search(all, { text: "x", limit: 3 })).toEqual({ merged: [{ hits: [], total: 0, words: [], filter: null }], limit: 3 });
    expect(await core.readFile(v, "attachments/a.png" as NotePath)).toEqual(new TextEncoder().encode("attachments/a.png"));
    expect(await core.listAttachments(v)).toEqual([{ path: "attachments/a.png", size: 3, linkedFrom: [] }]);
    expect(await core.listAttachments(v, "a.md" as NotePath)).toEqual([{ path: "attachments/a.png", size: 3, linkedFrom: ["a.md"] }]);
    expect(await core.fileInfo(v, "Work/a.pdf" as NotePath)).toEqual({ path: "Work/a.pdf", size: 3, linkedFrom: [] });
    expect(await core.getTask({ vault: v, path: "a.md" as NotePath, line: 1, id: null })).toEqual({ task: { title: "t" } });
    // R-3.10.34: the task's context pack, with the options as the dialog sends them.
    expect(await core.getTaskContext({ vault: v, path: "a.md" as NotePath, line: 1, id: null }, { exclude: ["Venue.md"] })).toEqual({ exclude: ["Venue.md"], items: [] });
    expect((await core.history(all, { limit: 1 })).map((e) => e.at)).toEqual(["2026-11-25T12:00:00Z"]);
    expect(await core.capturePreview("Call", [], "en-US")).toEqual({ title: "Call" });
    // R-3.7.15: a title edit's project, read by the task's vault's module.
    expect(await core.titleProject({ vault: v, path: "a.md" as NotePath, line: 1, id: null }, "Call #Bob")).toBeNull();
    await expect(core.readNote("nope" as VaultId, "a.md" as NotePath)).rejects.toMatchObject({ code: "notFound" });
  });

  it("hands link writes, chip states and previews to the vault's module as given (R-3.10.38)", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const v = (await core.openVault(BROWSER_VAULT)).id;
    const from = "Inbox.md" as NotePath;
    const to = { kind: "note", path: "Plan.md" as NotePath, heading: "Budget" } as const;
    const query = { kind: "task", syntax: "wiki", target: "t-1a2b" } as const;
    expect(await core.linkFor(v, from, to, "the plan", true)).toBe("[[Plan]]");
    expect(await core.linkStates(v, from, [query])).toEqual([{ kind: "missing" }]);
    expect(await core.linkPreview(v, from, query)).toEqual({ kind: "web", address: "https://example.org" });
    // R-3.10.40: an embed is read from the vault's module as given.
    const embed = { kind: "embed", syntax: "wiki", target: "Plan", heading: "Goals" } as const;
    expect(await core.embed(v, from, embed)).toEqual({ kind: "missing" });
    expect(fake.vaults[0]?.links).toEqual([
      ["linkFor", from, to, "the plan", true],
      ["linkStates", from, [query]],
      ["linkPreview", from, query],
      ["embed", from, embed],
    ]);
    const nope = "nope" as VaultId;
    await expect(core.linkFor(nope, from, to, null, false)).rejects.toMatchObject({ code: "notFound" });
    await expect(core.linkStates(nope, from, [query])).rejects.toMatchObject({ code: "notFound" });
    await expect(core.linkPreview(nope, from, query)).rejects.toMatchObject({ code: "notFound" });
    await expect(core.embed(nope, from, embed)).rejects.toMatchObject({ code: "notFound" });
    expect(fake.vaults[0]?.links).toHaveLength(4);
  });

  it("hands bookmarks, templates and procedures to the vault's module (R-3.3.99, R-3.10.39, R-3.10.43)", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const v = (await core.openVault(BROWSER_VAULT)).id;
    expect((await core.bookmarks(v)).items).toEqual([]);
    expect((await core.templates(v)).map((t) => t.title)).toEqual(["Meeting"]);
    expect(await core.templateText(v, "templates/Meeting.md" as NotePath, null)).toEqual({ text: "templates/Meeting.md>", cursor: null });
    // The note inserted into reaches the module, so `{{title}}` is its title (R-3.10.39).
    expect(await core.templateText(v, "templates/Meeting.md" as NotePath, "Plan.md" as NotePath)).toEqual({ text: "templates/Meeting.md>Plan.md", cursor: null });
    // R-3.10.43: the procedures come from the vault's module, in the app's shape.
    expect(await core.procedures(v)).toEqual([{ vault: v, path: "procedures/Onboarding.md", title: "Onboarding", project: null, inputs: ["client"] }]);
    // R-3.10.44: the offered ones, the project handed over as it is.
    expect(await core.offeredProcedures(v, "web")).toHaveLength(1);
    expect(await core.offeredProcedures(v, null)).toHaveLength(1);
    // R-3.10.54: the run preview, the request handed over as it is.
    const request = { procedure: "procedures/Onboarding.md" as NotePath, inputs: { client: "Acme" }, target: null };
    expect(await core.previewRun(v, request)).toMatchObject({ title: "Onboarding", steps: [] });
    expect(fake.vaults[0]?.calls).toEqual(
      expect.arrayContaining(["bookmarks", "templates", "templateText", "procedures", "offeredProcedures web", "offeredProcedures null", `previewRun ${JSON.stringify(request)}`]),
    );
    const nope = "nope" as VaultId;
    await expect(core.bookmarks(nope)).rejects.toMatchObject({ code: "notFound" });
    await expect(core.templates(nope)).rejects.toMatchObject({ code: "notFound" });
    await expect(core.procedures(nope)).rejects.toMatchObject({ code: "notFound" });
    await expect(core.templateText(nope, "templates/Meeting.md" as NotePath, null)).rejects.toMatchObject({ code: "notFound" });
  });

  it("writes through the client, reports flush conflicts and replayed notes as changes, and maps core errors", async () => {
    const { fake, core, events, stop, v } = await watched({ conflicts: ["a.md"], replayed: [{ path: "b.md", conflicts: [] }] });
    expect(events).toEqual([{ kind: "vaultChanged", vault: v, paths: ["b.md"] }]);
    expect(await core.applyOps(v, [])).toEqual({ files: [] });
    expect(await core.undo(v, "c")).toEqual({ files: [] });
    // Restore (R-3.10.32) is a write: it goes through the client, with the change as given.
    const before = events.length;
    expect(await core.restore(v, "c-9")).toEqual({ files: [] });
    expect(fake.vaults[0]?.calls).toContain("restore c-9");
    expect(events.slice(before)).toEqual([{ kind: "vaultChanged", vault: v, paths: ["a.md"] }]);
    // Restoring a version (R-3.10.41) is a write through the client, with the hash as read; a
    // note's versions, one version and the deleted notes are reads of that vault.
    expect(await core.restoreVersion(v, "Plan.md" as NotePath, "c-3", null)).toEqual({ files: [] });
    expect(fake.vaults[0]?.calls).toContain("restoreVersion Plan.md c-3 null");
    expect(await core.noteVersions(v, "Plan.md" as NotePath)).toMatchObject({ path: "Plan.md", groups: [] });
    expect(fake.vaults[0]?.calls).toContain("noteVersions Plan.md null");
    await core.noteVersions(v, "Plan.md" as NotePath, 50);
    expect(fake.vaults[0]?.calls).toContain("noteVersions Plan.md 50");
    expect(await core.readVersion(v, "Plan.md" as NotePath, "c-3")).toMatchObject({ text: "# Old\n" });
    expect(fake.vaults[0]?.calls).toContain("readVersion Plan.md c-3");
    expect(await core.deletedNotes(v, "2026-11-01T00:00:00Z")).toEqual([]);
    expect(fake.vaults[0]?.calls).toContain("deletedNotes 2026-11-01T00:00:00Z");
    // A bulk undo (R-3.10.42), dry run or not, is a write through the client, with the request
    // as given: the actor or kind, and the dry run's `until` so it covers only what that showed.
    const request = { since: "2026-11-25T09:00:00Z", until: "2026-11-25T10:00:00Z", actor: "agent:claude", actorKind: "agents" } as const;
    expect(await core.undoSince(v, request, true)).toMatchObject({ dry_run: true });
    expect(fake.vaults[0]?.calls).toContain(`undoSince ${JSON.stringify(request)} true`);
    expect(await core.undoChanges(v, ["c-4", "c-5"], false)).toMatchObject({ dry_run: false, undone: [] });
    expect(fake.vaults[0]?.calls).toContain("undoChanges c-4,c-5 false");
    // An agent's settings (R-3.3.88) are a write through the client too.
    await core.setAgent(v, "claude", { claim: "unassigned" });
    expect(fake.vaults[0]?.calls).toContain("setAgent claude");
    // The Agents page's activity (R-3.10.37) and reads (R-3.10.36) are reads of each vault.
    expect(await core.agentActivity({ kind: "all" })).toMatchObject([{ name: "claude", week: { completed: 1 } }]);
    expect(await core.agentReads({ kind: "all" }, { actor: "agent:claude" })).toEqual([]);
    // The web keeps no read log (R-3.3.97): off, the switch and Forget touch no vault.
    const calls = fake.vaults[0]?.calls.length;
    expect(await core.readsEnabled({ kind: "all" })).toBe(false);
    await core.setReadsEnabled({ kind: "all" }, true);
    expect(await core.forgetReads({ kind: "all" })).toBe(0);
    expect(fake.vaults[0]?.calls.length).toBe(calls);
    // Adding an attachment is a write: it goes through the client, with the file's bytes as given.
    expect(await core.addAttachment(v, "a.md" as NotePath, "x.png", new Uint8Array([1, 2]))).toEqual({ path: "attachments/x.png", link: "![[attachments/x.png]]", note: "a.md", size: 2 });
    expect(events.at(-1)).toEqual({ kind: "vaultChanged", vault: v, paths: ["a.md"] });
    // Attaching a file to a task (R-3.6.39) is a write in the task's vault, the address and bytes as given (app-ui-core#2).
    const at = { vault: v, path: "a.md" as NotePath, line: 1, id: null };
    events.length = 0;
    expect(await core.attachToTask(at, "x.pdf", new Uint8Array([1, 2, 3]))).toEqual({ path: "attachments/x.pdf", link: "[[attachments/x.pdf]]" });
    expect(fake.vaults[0]?.calls).toContain(`attachToTask ${JSON.stringify(at)} x.pdf 3`);
    expect(events.at(-1)).toMatchObject({ kind: "vaultChanged", vault: v });
    // Adding a file to a folder (R-3.10.26) is a write too, with the bytes as given.
    expect(await core.addFile(v, "Work", "r.pdf", new Uint8Array([1, 2, 3]))).toEqual({ path: "Work/r.pdf", link: "![[Work/r.pdf]]", size: 3 });
    await expect(core.capture({ vault: v, text: "", ignored: [], locale: "en-US" })).rejects.toMatchObject({ code: "invalid", message: "empty" });
    await expect(core.acknowledge(v, [])).rejects.toMatchObject({ code: "unavailable" });
    expect(await core.listConflicts(all)).toEqual([]);
    // R-3.6.141 to R-3.6.143: the browser's vault is in no folder a sync tool or git reaches.
    expect(await core.syncConflicts(all)).toEqual([]);
    expect(await core.syncNotice(v)).toBeNull();
    await core.dismissSyncNotice(v);
    await expect(core.resolveSyncConflict(v, { path: "a.md" as NotePath, copy: null, choice: "merge", this_hash: "h" as ContentHash, other_hash: "h" as ContentHash })).rejects.toMatchObject({ code: "unavailable" });
    await expect(core.excludeFromDropbox(v)).rejects.toMatchObject({ code: "unavailable" });
    await expect(core.gitMerge(v, false)).rejects.toMatchObject({ code: "unavailable" });
    expect(await core.syncStatus()).toEqual({ state: "local" });
    stop();
  });

  it("hands the people list's reads and writes to the vault's module, the writes flushed (R-3.10.45, R-3.10.46)", async () => {
    const { fake, core, events, stop, v } = await watched({ conflicts: ["a.md"] });
    const calls = () => fake.vaults[0]?.calls ?? [];
    // Reads: no flush, so no change from the flush's conflicts.
    const reads = events.length;
    expect(await core.people({ kind: "all" })).toEqual([{ vault: v, handle: "sam" }]);
    expect(await core.peopleFile(v)).toMatchObject({ vault: v, synced: false });
    expect(await core.defaultPersonHandle(v, "Lee Chen")).toBe("lee");
    expect(calls()).toEqual(expect.arrayContaining(["people", "peopleFile", "defaultPersonHandle Lee Chen"]));
    expect(events.length).toBe(reads);
    // Writes go through the client and flush; a missing handle or label reaches the module as null.
    const flushed = async (write: () => Promise<unknown>) => {
      const before = events.length;
      const result = await write();
      expect(events.slice(before)).toEqual([{ kind: "vaultChanged", vault: v, paths: ["a.md"] }]);
      return result;
    };
    expect(await flushed(() => core.addPerson(v, "Lee Chen"))).toBe("lee");
    expect(await flushed(() => core.addPerson(v, "Lee", "lee"))).toBe("lee");
    expect(await flushed(() => core.setPerson(v, "lee", "Lee C."))).toBeUndefined();
    expect(await flushed(() => core.removePerson(v, "lee"))).toBeUndefined();
    expect(await flushed(() => core.setAsideMembersFile(v))).toBe(".allmend/members.json.damaged-x");
    expect(await flushed(() => core.registerAgent(v, "claude"))).toBe(true);
    expect(await flushed(() => core.registerAgent(v, "claude", "Claude Code"))).toBe(true);
    expect(calls()).toEqual(
      expect.arrayContaining([
        "addPerson Lee Chen null",
        "addPerson Lee lee",
        "setPerson lee Lee C.",
        "removePerson lee",
        "setAsideMembersFile",
        "registerAgent claude null",
        "registerAgent claude Claude Code",
      ]),
    );
    const nope = "nope" as VaultId;
    await expect(core.addPerson(nope, "Lee")).rejects.toMatchObject({ code: "notFound" });
    await expect(core.peopleFile(nope)).rejects.toMatchObject({ code: "notFound" });
    stop();
  });

  it("lists a vault's folders, or one folder's subtree (the project Notes tab)", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const v = (await core.openVault(BROWSER_VAULT)).id;
    // The root is named after the vault (R-3.10.14); a root asked for lists that folder.
    expect(await core.listFolders(v)).toEqual([{ vault: "browser", path: "", name: "browser", folders: [], notes: [] }]);
    expect(await core.listFolders(v, "projects/Website" as NotePath)).toMatchObject([{ path: "projects/Website", name: "Website" }]);
    await expect(core.listFolders("nope" as VaultId)).rejects.toMatchObject({ code: "notFound" });
  });

  it("previews a capture against the vault it is for, else the first open one (R-3.7.15)", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    await core.openVault(BROWSER_VAULT);
    const second = (await core.openVault(registerFolder("Notes", { folderId: "n" }))).id;
    const [first, other] = fake.vaults;
    const previews = (v: { calls: string[] } | undefined) => v?.calls.filter((c) => c === "capturePreview").length;
    await core.capturePreview("Fix #Website", [], "en-US", second);
    expect([previews(first), previews(other)]).toEqual([0, 1]);
    await core.capturePreview("Fix #Website", [], "en-US");
    expect([previews(first), previews(other)]).toEqual([1, 1]);
    await expect(core.capturePreview("x", [], "en-US", "nope" as VaultId)).rejects.toMatchObject({ code: "notFound" });
    expect([previews(first), previews(other)]).toEqual([1, 1]);
  });

  it("passes the Date format's order to the capture preview, or none (R-3.7.12)", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const v = (await core.openVault(BROWSER_VAULT)).id;
    await core.capturePreview("Call 3/4", [], "en-US", undefined, "dmy");
    await core.capturePreview("Call 3/4", [], "en-US", v);
    expect(fake.vaults[0]?.previews).toEqual([
      ["Call 3/4", [], "en-US", "dmy"],
      ["Call 3/4", [], "en-US", null],
    ]);
  });

  it("keeps refreshing every vault when one of them fails (R-3.12.2)", async () => {
    vi.useFakeTimers();
    const folder = registerFolder("Notes", { picked: true });
    const fake = fakeModule({ changed: ["Inbox.md"], refreshFailsFor: folder });
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const events: CoreEvent[] = [];
    core.subscribe((e) => events.push(e));
    await core.openVault(folder);
    await core.openVault(BROWSER_VAULT);
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    expect(events).toContainEqual({ kind: "vaultChanged", vault: "browser", paths: ["Inbox.md"] });
  });

  it("R-3.6.31: names each vault whose query fails, with the others' tasks", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const folder = (await core.openVault(registerFolder("Notes", { picked: true }))).id;
    await core.openVault(BROWSER_VAULT);
    const vault = fake.vaults[0];
    if (vault === undefined) throw new Error("no vault");
    vault.queryTasks = () => ({ ok: false, error: { kind: "unknown_key", start: 0, end: 1 } });
    expect(await core.queryTasks(all, { kind: "builtin", view: "today" })).toEqual({
      ok: true,
      tasks: [{ title: "browser task" }],
      failed: [{ vault: folder, error: { kind: "unknown_key", start: 0, end: 1 } }],
    });
  });

  it("R-3.6.32: tells the UI when the device's time zone changes, on the timer and on focus", async () => {
    vi.useFakeTimers();
    let zone = "Europe/Berlin";
    const core = createWasmCore(() => Promise.resolve(fakeModule().module), { zone: () => zone });
    const events: CoreEvent[] = [];
    core.subscribe((e) => events.push(e));
    await core.openVault(BROWSER_VAULT);
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    expect(events).toEqual([]);
    zone = "Asia/Tokyo";
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    expect(events).toEqual([{ kind: "timeZoneChanged" }]);
    zone = "Europe/Berlin";
    window.dispatchEvent(new Event("focus"));
    expect(events).toEqual([{ kind: "timeZoneChanged" }, { kind: "timeZoneChanged" }]);
  });

  it("R-3.6.35: passes a refresh failure no caller sees to the report", async () => {
    vi.useFakeTimers();
    const report = vi.fn();
    const fake = fakeModule({ failWith: { code: "internal", message: "bug" } });
    const core = createWasmCore(() => Promise.resolve(fake.module), { report });
    await core.openVault(BROWSER_VAULT);
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    expect(report).toHaveBeenCalledWith({ code: "internal", message: "bug" }, "refresh");
  });

  it("R-3.6.35: reports every vault's refresh failure, so an internal one isn't hidden behind another's", async () => {
    vi.useFakeTimers();
    const report = vi.fn();
    const folder = registerFolder("Notes", { picked: true });
    // The folder's permission lapsed (expected); the browser vault's refresh hits a bug.
    const fake = fakeModule({ refreshFails: { [folder]: { code: "io", message: "permission lapsed" }, browser: { code: "internal", message: "bug" } } });
    const core = createWasmCore(() => Promise.resolve(fake.module), { report });
    await core.openVault(folder);
    await core.openVault(BROWSER_VAULT);
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    expect(report.mock.calls).toEqual([
      [{ code: "io", message: "permission lapsed" }, "refresh"],
      [{ code: "internal", message: "bug" }, "refresh"],
    ]);
  });

  it("R-3.6.116: lists each vault's summary as the vault has it now, not as it opened", async () => {
    // Before the fix `listVaults` gave the summary read at open, so in the browser Settings
    // showed a `history_days` another tab or device changed only after a reopen.
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const v = await core.openVault(BROWSER_VAULT);
    const vault = fake.vaults[0];
    if (vault === undefined) throw new Error("no vault opened");
    vault.summary = () => ({ id: v.id, name: v.name, location: { kind: "browser" }, history_days: 90 });
    expect((await core.listVaults())[0]?.history_days).toBe(90);
  });

  it("gives each picked folder its own vault, whatever the folders are called", async () => {
    const fake = fakeModule();
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const first = await core.openVault(registerFolder("Notes-2", { folderId: "id-1" }));
    const second = await core.openVault(registerFolder("Notes", { folderId: "id-2" }));
    expect(second.id).not.toBe(first.id);
    expect((await core.listVaults()).map((v) => v.id)).toEqual([first.id, second.id]);
    // Whatever the counter: a name ending like a key never meets another key.
    const keys = ["A#3", "A", "A#3#4", "A"].map((name) => registerFolder(name, {}));
    expect(new Set(keys).size).toBe(keys.length);
  });

  it("takes in changes from outside the tab when the window gets focus (R-3.12.3)", async () => {
    const events = await browserVaultWithOutsideChange();
    window.dispatchEvent(new Event("focus"));
    await vi.advanceTimersByTimeAsync(0);
    expect(events).toContainEqual({ kind: "vaultChanged", vault: "browser", paths: ["Inbox.md"] });
  });

  it("runs one refresh per vault at a time, however long one takes", async () => {
    vi.useFakeTimers();
    const fake = fakeModule();
    let running = 0;
    let most = 0;
    let started = 0;
    const slow = (): ClientLike["refresh"] => () => {
      started += 1;
      running += 1;
      most = Math.max(most, running);
      return new Promise((resolve) => {
        setTimeout(() => {
          running -= 1;
          resolve({ changed: [], foldersChanged: false });
        }, 4 * REFRESH_MS);
      });
    };
    const { module } = fake;
    const create = module.createClient.bind(module);
    module.createClient = (vault, walId) => ({ ...create(vault, walId), refresh: slow() });
    const core = createWasmCore(() => Promise.resolve(fake.module));
    await core.openVault(BROWSER_VAULT);
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    window.dispatchEvent(new Event("focus"));
    await vi.advanceTimersByTimeAsync(3 * REFRESH_MS);
    expect(started).toBe(1);
    expect(most).toBe(1);
    // Once it is done, the next tick refreshes again.
    await vi.advanceTimersByTimeAsync(2 * REFRESH_MS);
    expect(started).toBe(2);
    expect(most).toBe(1);
  });

  it("R-3.10.15: tells the views when another tab made or removed folders, so the tree re-lists", async () => {
    vi.useFakeTimers();
    const fake = fakeModule({ foldersChanged: true });
    const core = createWasmCore(() => Promise.resolve(fake.module));
    const events: CoreEvent[] = [];
    core.subscribe((e) => events.push(e));
    await core.openVault(BROWSER_VAULT);
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    expect(events).toContainEqual({ kind: "vaultChanged", vault: "browser", paths: [] });
  });

  it("takes in changes from outside the tab on a timer", async () => {
    const events = await browserVaultWithOutsideChange();
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    expect(events).toContainEqual({ kind: "vaultChanged", vault: "browser", paths: ["Inbox.md"] });
  });
});

/**
 * A module with PDF support over the fake vault: a worker that opens a one-page PDF and ends it
 * after `pageMs` (0: at once), the cache in `cached`, every worker's start page in `workers` and
 * every terminate counted.
 */
function pdfModule(fake: ReturnType<typeof fakeModule>, pageMs = 0) {
  const cached = new Map<string, unknown>();
  const workers: number[] = [];
  const terminated: number[] = [];
  const module = {
    ...fake.module,
    pdf: {
      contentHash: (bytes: Uint8Array) => `h${String(bytes.length)}`,
      entryNew: (): PdfEntry => ({ state: "partial", next: 1, pages: 0 }),
      entryApply: (entry: PdfEntry, line: string): PdfEntry => (line.startsWith('{"done"') ? { ...entry, state: "done" } : entry),
      entrySkip: (entry: PdfEntry): PdfEntry => ({ ...entry, state: "too-large" }),
      entryCurrent: () => true,
      worker: () => {
        let timer: ReturnType<typeof setTimeout> | undefined;
        return {
          start: (_bytes: Uint8Array, start: number, on: (m: { line: string }) => void) => {
            workers.push(start);
            on({ line: '{"open":true,"pages":1}' });
            timer = setTimeout(() => {
              on({ line: '{"done":true,"pages":1}' });
            }, pageMs);
          },
          terminate: () => {
            clearTimeout(timer);
            terminated.push(workers.length);
          },
        };
      },
      cache: (walId: string) => ({
        get: (h: string) => Promise.resolve(cached.get(`${walId}|${h}`) as never),
        put: (h: string, e: unknown) => {
          cached.set(`${walId}|${h}`, e);
          return Promise.resolve();
        },
        retain: () => Promise.resolve(),
        clear: () => {
          cached.clear();
          return Promise.resolve();
        },
      }),
      limits: { fileMs: 60_000, pageMs: 60_000, openMs: 500 },
      idleMs: 10,
    },
  };
  return { module, cached, workers, terminated };
}

/** The browser vault opened on `pdf`'s module, its one PDF `a.pdf` (five bytes) still to read. */
async function openWithPdf(fake: ReturnType<typeof fakeModule>, pdf: ReturnType<typeof pdfModule>, report?: (error: unknown, operation: string) => void) {
  const core = createWasmCore(() => Promise.resolve(pdf.module), report === undefined ? {} : { report });
  const v = (await core.openVault(BROWSER_VAULT)).id;
  const vault = fake.vaults[0];
  if (vault === undefined) throw new Error("no vault");
  vault.pdfPlan = () => ({ items: [{ path: "a.pdf", len: 5 }] });
  vault.pdfRecord = (hashed) => hashed;
  return { core, v, vault };
}

describe("R-3.2.48: PDFs in the web core", () => {
  afterEach(() => {
    window.localStorage.clear();
  });

  it("reads the vault's PDFs in a worker after opening, takes their text in, and keeps it in the vault's cache", async () => {
    const fake = fakeModule({});
    const { module, cached, workers } = pdfModule(fake);
    let plan = { items: [{ path: "a.pdf", len: 3 }] };
    const core = createWasmCore(() => Promise.resolve(module));
    const v = (await core.openVault(BROWSER_VAULT)).id;
    const vault = fake.vaults[0];
    if (vault === undefined) throw new Error("no vault");
    // The fake vault lists one PDF and says it is still to read.
    let plans = 0;
    vault.pdfPlan = () => {
      plans += 1;
      return plan;
    };
    vault.pdfRecord = (hashed) => hashed;
    await vi.waitFor(() => {
      expect(vault.calls).toContain("pdfTakeIn h5");
    });
    expect(workers).toEqual([1]);
    // The fake reads a file as its path's bytes: "a.pdf", five of them.
    expect(cached.get("browser|h5")).toMatchObject({ state: "done" });
    expect(vault.calls).toContain("setPdfScanning true");
    // The status and "Read PDFs again" go to the vault's module; reading again empties the cache.
    expect(await core.searchStatus({ kind: "vault", vault: v }, "de-CH")).toEqual([{ vault: "v", pdfs: { total: 0 } }]);
    expect(vault.calls).toContain("searchIndexStatus de-CH");
    expect(await core.readPdfsAgain(v)).toBe(2);
    expect(cached.size).toBe(0);
    // Closed: the scan stops; no pass looks at the vault again.
    plan = { items: [] };
    await core.closeVault(v);
    await new Promise((resolve) => setTimeout(resolve, 30));
    const after = plans;
    await new Promise((resolve) => setTimeout(resolve, 60));
    expect(plans).toBe(after);
  });

  it("reads PDFs whatever an earlier build kept for its switch (always on, §Q8 (b))", async () => {
    // An earlier build kept "Search inside PDFs" off in local storage; it is ignored, not removed.
    window.localStorage.setItem(`pdf-search:${BROWSER_VAULT}`, "off");
    const fake = fakeModule({});
    const pdf = pdfModule(fake);
    const { core, v, vault } = await openWithPdf(fake, pdf);
    await vi.waitFor(() => {
      expect(vault.calls).toContain("pdfTakeIn h5");
    });
    expect(pdf.workers).toEqual([1]);
    expect(vault.calls.some((c) => c.startsWith("setPdfSearch"))).toBe(false);
    expect(window.localStorage.getItem(`pdf-search:${BROWSER_VAULT}`)).toBe("off");
    await core.closeVault(v);
  });

  it("read again during a pass: the PDF being read keeps nothing of that read and is read anew", async () => {
    const fake = fakeModule({});
    const pdf = pdfModule(fake, 200);
    const { core, v } = await openWithPdf(fake, pdf);
    await vi.waitFor(() => {
      expect(pdf.workers).toEqual([1]);
    });
    await core.readPdfsAgain(v);
    await vi.waitFor(() => {
      expect(pdf.terminated.length).toBeGreaterThan(0);
    });
    // A new pass reads it from its first page, and keeps that read.
    await vi.waitFor(() => {
      expect(pdf.workers).toEqual([1, 1]);
      expect(pdf.cached.get("browser|h5")).toMatchObject({ state: "done" });
    });
    await core.closeVault(v);
  });

  it("a PDF the refresh reports changed is hashed again, and a failed pass goes to the report", async () => {
    const fake = fakeModule({ changed: ["a.pdf"] });
    const pdf = pdfModule(fake);
    const report = vi.fn();
    const { core, v, vault } = await openWithPdf(fake, pdf, report);
    await vi.waitFor(() => {
      expect(pdf.cached.get("browser|h5")).toMatchObject({ state: "done" });
    });
    const reads = () => vault.calls.filter((c) => c === "readFile").length;
    const before = reads();
    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => {
      expect(reads()).toBeGreaterThan(before);
    });
    vault.pdfPlan = () => {
      throw new Error("plan failed");
    };
    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => {
      expect(report).toHaveBeenCalledWith(new Error("plan failed"), "pdfScan");
    });
    // Reported once, not on every pass while it fails.
    await new Promise((resolve) => setTimeout(resolve, 60));
    expect(report.mock.calls.filter(([, op]) => op === "pdfScan")).toHaveLength(1);
    await core.closeVault(v);
  });
});

describe("R-3.12.8 to R-3.12.12: the web core with its server's sync", () => {
  /** A sync that records what the core hands it, the claims answered as `claimed`. */
  function fakeSync(claimed: unknown = null) {
    const log: string[] = [];
    let bound: CoreSide | null = null;
    const sync: WebSync = {
      server: { origin: "https://s" } as WebServer,
      bind: (_host, core) => {
        bound = core;
        log.push("bind");
      },
      attach: (id, mounted) => {
        log.push(`attach ${id} ${mounted.lock}`);
      },
      detach: (id) => log.push(`detach ${id}`),
      summary: () => ({ state: "synced", vault: "browser" as VaultId, vaults: [] }),
      localChanged: (id) => log.push(`localChanged ${id}`),
      roundAll: () => log.push("roundAll"),
      claim: (id, ops) => {
        log.push(`claim ${id} ${String(ops.length)}`);
        return Promise.resolve(claimed as never);
      },
      upload: () => Promise.resolve(),
      link: () => Promise.resolve(),
      open: (id) => (bound === null ? Promise.reject(new Error("unbound")) : bound.openFromServer(id, "Shared", { userId: "u", email: "e", deviceId: "d1", deviceName: "Firefox" }, { cancelStreams: () => undefined } as never)),
      create: (id, name, created) => (bound === null ? Promise.reject(new Error("unbound")) : bound.setUpServerVault(id, name, created)),
      opened: () => Promise.resolve(new Map()),
      serverVaultOf: () => Promise.resolve(null),
      disconnect: () => Promise.resolve(),
      liveTargets: () => new Map(),
      onTargets: () => () => undefined,
      people: () => Promise.resolve({ me: null, names: {} }),
    };
    return { sync, log };
  }

  it("hands each opened vault to the sync, edits and focus to its rounds, and lists conflicts and status from it", async () => {
    const fake = fakeModule();
    const { sync, log } = fakeSync();
    const core = createWasmCore(() => Promise.resolve(fake.module), { sync });
    const v = (await core.openVault(BROWSER_VAULT)).id;
    expect(log).toEqual(["bind", `attach ${v} browser`]);
    await core.applyOps(v, []);
    expect(log).toContain(`localChanged ${v}`);
    window.dispatchEvent(new Event("focus"));
    expect(log).toContain("roundAll");
    expect(await core.listConflicts(all)).toEqual([]);
    expect(fake.vaults[0]?.calls).toContain("conflicts");
    expect(await core.syncStatus()).toMatchObject({ state: "synced" });
    await core.closeVault(v);
    expect(log.at(-1)).toBe(`detach ${v}`);
  });

  it("R-3.12.1: hands a change the refresh found outside the tab to the sync, and nothing when it found none", async () => {
    // Regression (task app-sync/08, 2026-12-22): another program's edit in a picked folder was
    // taken in by the refresh, but never counted while signed out nor pushed by a round.
    vi.useFakeTimers();
    try {
      const quiet = fakeSync();
      const still = createWasmCore(() => Promise.resolve(fakeModule().module), { sync: quiet.sync });
      const s = (await still.openVault(BROWSER_VAULT)).id;
      await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
      expect(quiet.log).not.toContain(`localChanged ${s}`);
      await still.closeVault(s);
      const { sync, log } = fakeSync();
      const core = createWasmCore(() => Promise.resolve(fakeModule({ changed: ["Inbox.md"] }).module), { sync });
      const v = (await core.openVault(BROWSER_VAULT)).id;
      await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
      expect(log).toContain(`localChanged ${v}`);
      await core.closeVault(v);
    } finally {
      vi.useRealTimers();
    }
  });

  it("sends a claim through the sync when it takes it, else applies the ops in the session (R-3.4.30)", async () => {
    const fake = fakeModule();
    const confirmed = { files: [{ path: "a.md", hash: null }] };
    const { sync } = fakeSync(confirmed);
    const core = createWasmCore(() => Promise.resolve(fake.module), { sync });
    const v = (await core.openVault(BROWSER_VAULT)).id;
    expect(await core.applyOps(v, [{ kind: "release_claim", task: { vault: v, path: "a.md" as NotePath, line: 1, id: null } }])).toBe(confirmed);
    expect(fake.vaults[0]?.calls).not.toContain("applyOps");
    const local = fakeSync(null);
    const other = createWasmCore(() => Promise.resolve(fakeModule().module), { sync: local.sync });
    const w = (await other.openVault(BROWSER_VAULT)).id;
    expect(await other.applyOps(w, [])).toEqual({ files: [] });
  });

  it("downloads a server vault into its own browser folder once, opens it from there after, and on the next visit", async () => {
    const fake = fakeModule();
    const folders = new Map<string, MemoryStorage>();
    fake.module.openOpfs = (id) => {
      const storage = folders.get(id) ?? new MemoryStorage();
      folders.set(id, storage);
      return Promise.resolve(storage);
    };
    const downloads: unknown[][] = [];
    fake.module.openFromServer = (id, storage, _http, ...rest) => {
      downloads.push([id, ...rest]);
      void (storage as MemoryStorage).write(".allmend/config.toml", new TextEncoder().encode("name = 'Shared'\n"));
      // As vault-wasm's `download`: the remote last.
      void (storage as MemoryStorage).write(".allmend/local/remote.json", new TextEncoder().encode('{"server":"https://s","vault_id":"sv9"}'));
      return fake.module.openVault(id, storage, {});
    };
    const { sync, log } = fakeSync();
    const core = createWasmCore(() => Promise.resolve(fake.module), { sync });
    expect(await sync.open("sv9")).toBe("server:sv9");
    expect(downloads).toEqual([["server:sv9", "https://s", "sv9", "Shared", "d1", "Firefox"]]);
    expect(log).toContain("attach server:sv9 server:sv9");
    // Open already: the same vault.
    expect(await sync.open("sv9")).toBe("server:sv9");
    await core.closeVault("server:sv9" as VaultId);
    // Opened again after closing: downloaded already, it opens from the browser's storage, and on the next visit.
    expect(await sync.open("sv9")).toBe("server:sv9");
    expect(downloads).toHaveLength(1);
    const next = fakeSync();
    const visit = createWasmCore(() => Promise.resolve(fake.module), { sync: next.sync });
    expect((await visit.listVaults()).map((s) => s.id)).toEqual(["server:sv9"]);
    // A build with no sync opens no server vault.
    const plain = createWasmCore(() => Promise.resolve(fake.module));
    expect(await plain.listVaults()).toEqual([]);
  });

  // The product owner, 2026-12-26: a New vault on the web "same as desktop" (R-3.12.12).
  it("sets a New vault up as every new vault is, named so, in the folder its server vault syncs into, opened again on the next visit", async () => {
    const fake = fakeModule();
    const { sync, log } = fakeSync();
    createWasmCore(() => Promise.resolve(fake.module), { sync });
    const created = { statuses: ["Offen", "Erledigt"], locale: "de-CH", starters: true };
    expect(await sync.create("sv9", "Garten", created)).toBe("server:sv9");
    expect(fake.opened).toEqual([{ id: "server:sv9", storage: { opfs: "server-sv9" }, init: { init: { name: "Garten", timezone: "UTC", ...created } } }]);
    expect(log).toContain("attach server:sv9 server:sv9");
    const visit = createWasmCore(() => Promise.resolve(fake.module), { sync: fakeSync().sync });
    expect((await visit.listVaults()).map((s) => s.id)).toEqual(["server:sv9"]);
  });

  it("downloads again what a download that did not finish left: a config with no remote is no vault (E13)", async () => {
    const fake = fakeModule();
    const folder = new MemoryStorage();
    fake.module.openOpfs = () => Promise.resolve(folder);
    const text = (s: string) => new TextEncoder().encode(s);
    let attempts = 0;
    fake.module.openFromServer = async (id, storage) => {
      attempts += 1;
      const files = storage as MemoryStorage;
      expect(await files.list()).toEqual([]);
      await files.write(".allmend/config.toml", text("name = 'Shared'\n"));
      await files.write("half.md", text("only part of it"));
      // The first attempt fails before the remote is written (a full storage, a closed tab).
      if (attempts === 1) throw new Error("quota");
      await files.write(".allmend/local/remote.json", text('{"server":"https://s","vault_id":"sv9"}'));
      return fake.module.openVault(id, storage, {});
    };
    const { sync } = fakeSync();
    createWasmCore(() => Promise.resolve(fake.module), { sync });
    await expect(sync.open("sv9")).rejects.toThrow("quota");
    expect(await folder.read(".allmend/config.toml")).not.toBeNull();
    expect(window.localStorage.getItem("web-server-vaults") ?? "[]").not.toContain("sv9");
    expect(await sync.open("sv9")).toBe("server:sv9");
    expect(attempts).toBe(2);
  });

  /** A server vault's browser folder whose download writes its config and then its remote, counted. */
  function serverFolder() {
    const fake = fakeModule();
    const folder = new MemoryStorage();
    fake.module.openOpfs = () => Promise.resolve(folder);
    const text = (s: string) => new TextEncoder().encode(s);
    const downloads = { count: 0 };
    fake.module.openFromServer = async (id, storage) => {
      downloads.count += 1;
      await (storage as MemoryStorage).write(".allmend/config.toml", text("name = 'Shared'\n"));
      await (storage as MemoryStorage).write(".allmend/local/remote.json", text('{"server":"https://s","vault_id":"sv9"}'));
      return fake.module.openVault(id, storage, {});
    };
    /** Disconnected here (the remote removed), edited and closed, then Open from server: the edit is kept, nothing downloaded again. */
    const keepsEditsAfterDisconnect = async (core: ReturnType<typeof createWasmCore>, sync: WebSync) => {
      await folder.remove(".allmend/local/remote.json");
      await folder.write("only-here.md", text("- [ ] written after the disconnect\n"));
      await core.closeVault("server:sv9" as VaultId);
      expect(await sync.open("sv9")).toBe("server:sv9");
      expect(downloads.count).toBe(1);
      expect(new TextDecoder().decode((await folder.read("only-here.md")) ?? new Uint8Array())).toBe("- [ ] written after the disconnect\n");
    };
    return { fake, folder, keepsEditsAfterDisconnect };
  }

  it("opens a server vault disconnected here as it is from Open from server, never clearing its edits (R-3.12.12, E13)", async () => {
    const { fake, keepsEditsAfterDisconnect } = serverFolder();
    const { sync } = fakeSync();
    const core = createWasmCore(() => Promise.resolve(fake.module), { sync });
    expect(await sync.open("sv9")).toBe("server:sv9");
    await keepsEditsAfterDisconnect(core, sync);
  });

  it("counts a download as finished once its remote is written, even when opening it then fails: a later disconnect keeps its edits (R-3.12.12, E13)", async () => {
    const { fake, keepsEditsAfterDisconnect } = serverFolder();
    // The first opening fails after the download (replaying the write-ahead copy).
    const create = fake.module.createClient.bind(fake.module);
    let failures = 1;
    fake.module.createClient = (vault, walId) => {
      const client = create(vault, walId);
      if (failures === 0) return client;
      failures -= 1;
      return { ...client, recover: () => Promise.reject(new Error("replay")) };
    };
    const { sync } = fakeSync();
    const core = createWasmCore(() => Promise.resolve(fake.module), { sync });
    await expect(sync.open("sv9")).rejects.toThrow("replay");
    expect(downloadUnfinished("sv9")).toBe(false);
    // Opened then from its folder.
    expect(await sync.open("sv9")).toBe("server:sv9");
    await keepsEditsAfterDisconnect(core, sync);
  });

  it("drops a mark an earlier download left once its folder is seen to hold the remote", async () => {
    const fake = fakeModule();
    const folder = new MemoryStorage();
    fake.module.openOpfs = () => Promise.resolve(folder);
    await folder.write(".allmend/config.toml", new TextEncoder().encode("name = 'Shared'\n"));
    await folder.write(".allmend/local/remote.json", new TextEncoder().encode('{"server":"https://s","vault_id":"sv9"}'));
    markDownload("sv9", true);
    const { sync } = fakeSync();
    createWasmCore(() => Promise.resolve(fake.module), { sync });
    expect(await sync.open("sv9")).toBe("server:sv9");
    expect(downloadUnfinished("sv9")).toBe(false);
  });

  it("marks a download as unfinished until it is marked done, and reads a broken or full store as none", () => {
    expect(downloadUnfinished("sv1")).toBe(false);
    markDownload("sv1", true);
    markDownload("sv2", true);
    expect([downloadUnfinished("sv1"), downloadUnfinished("sv2")]).toEqual([true, true]);
    markDownload("sv1", false);
    expect([downloadUnfinished("sv1"), downloadUnfinished("sv2")]).toEqual([false, true]);
    window.localStorage.setItem("web-server-downloads", "{not json");
    expect(downloadUnfinished("sv2")).toBe(false);
    window.localStorage.setItem("web-server-downloads", '{"sv2":1}');
    expect(downloadUnfinished("sv2")).toBe(false);
    const full = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("quota");
    });
    expect(() => {
      markDownload("sv3", true);
    }).not.toThrow();
    full.mockRestore();
    expect(downloadUnfinished("sv3")).toBe(false);
  });

  it("names a server vault's download by one key and reads the vault back from it", () => {
    fc.assert(
      fc.property(fc.string(), (id) => {
        expect(serverVaultOf(serverVaultKey(id))).toBe(id);
      }),
    );
    expect(serverVaultOf(BROWSER_VAULT)).toBeNull();
    expect(serverVaultOf("folder-1")).toBeNull();
  });

  it("refuses to download without the module's sync, and reports a remembered vault that won't open", async () => {
    const fake = fakeModule();
    fake.module.openOpfs = () => Promise.resolve(new MemoryStorage());
    const { sync } = fakeSync();
    createWasmCore(() => Promise.resolve(fake.module), { sync });
    await expect(sync.open("sv1")).rejects.toMatchObject({ code: "unavailable" });
    window.localStorage.setItem("web-server-vaults", JSON.stringify(["sv2"]));
    const reported: string[] = [];
    const broken = fakeModule();
    broken.module.openVault = () => Promise.reject(new Error("quota"));
    const visit = createWasmCore(() => Promise.resolve(broken.module), { sync: fakeSync().sync, report: (_e, op) => reported.push(op) });
    expect(await visit.listVaults()).toEqual([]);
    expect(reported).toEqual(["openServerVault"]);
  });
});
