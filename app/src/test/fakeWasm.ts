// SPDX-License-Identifier: AGPL-3.0-or-later
// A stand-in for vault-wasm's module, for tests of the web core (core/wasm.ts) and of what is
// built on it (runtime.ts): vaults that record their calls, and clients whose writes and
// refreshes fail as a test asks.
import type { ClientLike, WasmModule, WebVaultLike } from "../core/wasm";

export function fakeVault(id: string): WebVaultLike & { calls: string[]; previews: unknown[][]; links: unknown[][] } {
  const calls: string[] = [];
  /** Each capturePreview's arguments, as the module got them. */
  const previews: unknown[][] = [];
  /** Each linkFor, linkStates, linkPreview and embed call: its name, then its arguments as the module got them. */
  const links: unknown[][] = [];
  const linkCall = (name: string, args: unknown[], value: unknown) => {
    links.push([name, ...args]);
    return record(name, value);
  };
  const record = (name: string, value: unknown) => {
    calls.push(name);
    return value;
  };
  const vault: WebVaultLike & { calls: string[]; previews: unknown[][]; links: unknown[][] } = {
    calls,
    previews,
    links,
    summary: () => ({ id, name: id, location: { kind: "browser" } }),
    queryTasks: (q) => record("queryTasks", (q as { kind: string }).kind === "query" ? { ok: false, error: { kind: "unknown_key", start: 0, end: 1 } } : { ok: true, tasks: [{ title: `${id} task` }] }),
    // As the module's: `queryTasks`'s answer as JSON text (whatever a test set `queryTasks` to),
    // recorded under its own name, so a test sees which of the two the adapter called.
    queryTasksText: (q, status, assign) => {
      const before = calls.length;
      const answer = JSON.stringify(vault.queryTasks(q, status, assign));
      calls.splice(before);
      calls.push("queryTasksText");
      return answer;
    },
    getTask: () => record("getTask", { task: { title: "t" } }),
    titleProject: () => record("titleProject", null),
    getTaskContext: (_task, options) => record("getTaskContext", { exclude: (options as { exclude?: readonly string[] }).exclude ?? [], items: [] }),
    listProjects: () => record("listProjects", [{ key: "p" }]),
    listNotes: () => record("listNotes", [{ path: "a.md" }]),
    listViews: () => record("listViews", []),
    listAssignees: () => record("listAssignees", ["sam", "mia"]),
    listAgents: () => record("listAgents", [{ vault: id, name: "claude" }]),
    agentActivity: () => record("agentActivity", [{ vault: id, name: "claude", days: [], week: { completed: 1, created: 0, edited: 0, asked: 0 } }]),
    agentReads: () => record("agentReads", []),
    linkFor: (...args) => linkCall("linkFor", args, "[[Plan]]"),
    linkStates: (...args) => linkCall("linkStates", args, [{ kind: "missing" }]),
    linkPreview: (...args) => linkCall("linkPreview", args, { kind: "web", address: "https://example.org" }),
    embed: (...args) => linkCall("embed", args, { kind: "missing" }),
    bookmarks: () => record("bookmarks", { vault: id, path: "Bookmarks.md", items: [] }),
    templates: () => record("templates", [{ vault: id, path: "templates/Meeting.md", title: "Meeting" }]),
    procedures: () => record("procedures", [{ vault: id, path: "procedures/Onboarding.md", title: "Onboarding", project: null, inputs: ["client"] }]),
    offeredProcedures: (project) => record(`offeredProcedures ${project ?? "null"}`, [{ vault: id, path: "procedures/Onboarding.md", title: "Onboarding", project: null, inputs: ["client"] }]),
    previewRun: (request) => record(`previewRun ${JSON.stringify(request)}`, { title: "Onboarding", target: { kind: "inbox" }, steps: [], sections: [] }),
    templateText: (template, into) => record("templateText", { text: `${template}>${into ?? ""}`, cursor: null }),
    // The agent's name goes into the call's name, so a test sees what the module was handed.
    setAgent: (name) => record(`setAgent ${name}`, undefined),
    people: () => record("people", [{ vault: id, handle: "sam" }]),
    peopleFile: () => record("peopleFile", { vault: id, synced: false, collaborators: [], damaged: null, skipped: [], members_as_of: null }),
    defaultPersonHandle: (name) => record(`defaultPersonHandle ${name}`, "lee"),
    // `String(...)` so an `undefined` the adapter should have made `null` shows as such.
    addPerson: (name, handle) => record(`addPerson ${name} ${String(handle)}`, handle ?? "lee"),
    setPerson: (handle, name) => record(`setPerson ${handle} ${name}`, undefined),
    removePerson: (handle) => record(`removePerson ${handle}`, undefined),
    setAsideMembersFile: () => record("setAsideMembersFile", ".allmend/members.json.damaged-x"),
    registerAgent: (name, label) => record(`registerAgent ${name} ${String(label)}`, true),
    readNote: (n) => record("readNote", { text: n }),
    backlinks: () => record("backlinks", []),
    graph: (request) => record("graph", { nodes: [], edges: [], truncated: false, clustered: false, matched: 0, request }),
    // The request goes into the call's name, so a test sees the module got it whole.
    noteHealth: (request) => record(`noteHealth ${JSON.stringify(request)}`, { kind: (request as { kind: string }).kind, items: [], next: null }),
    stats: (request) => record(`stats ${JSON.stringify(request)}`, { kind: (request as { kind: string }).kind }),
    resolveLink: (from, link) => record("resolveLink", { note: `${from}>${(link as { target: string }).target}` }),
    // `from` goes into the call's name, so a test sees the module got it (R-3.2.24).
    suggest: (_text, _kinds, from, limit) => record(`suggest ${String(from)}${limit === undefined ? "" : ` ${String(limit)}`}`, [{ label: "x" }]),
    search: () => record("search", { hits: [], total: 0, words: [], filter: null }),
    searchIndexStatus: (locale) => record(`searchIndexStatus ${String(locale)}`, { vault: "v", pdfs: { total: 0 } }),
    readPdfsAgain: () => record("readPdfsAgain", 2),
    pdfPlan: () => record("pdfPlan", { items: [] }),
    pdfRecord: (hashed) => record(`pdfRecord ${JSON.stringify(hashed)}`, []),
    pdfTakeIn: (hash) => record(`pdfTakeIn ${hash}`, undefined),
    setPdfScanning: (scanning) => record(`setPdfScanning ${String(scanning)}`, undefined),
    addAttachment: (note, name, bytes) => record("addAttachment", { path: `attachments/${name}`, link: `![[attachments/${name}]]`, note, size: bytes.length }),
    // The task, the name and the bytes' length go into the call's name, so a test sees the module got them as given.
    attachToTask: (task, name, bytes) => record(`attachToTask ${JSON.stringify(task)} ${name} ${String(bytes.length)}`, { path: `attachments/${name}`, link: `[[attachments/${name}]]` }),
    addFile: (folder, name, bytes) => record("addFile", { path: `${folder}/${name}`, link: `![[${folder}/${name}]]`, size: bytes.length }),
    readFile: (path) => record("readFile", new TextEncoder().encode(path)),
    fileInfo: (path) => record("fileInfo", { path, size: 3, linkedFrom: [] }),
    listAttachments: (note) => record("listAttachments", [{ path: "attachments/a.png", size: 3, linkedFrom: note === null ? [] : [note] }]),
    history: () => record("history", [{ at: "2026-11-25T10:00:00Z" }, { at: "2026-11-25T12:00:00Z" }]),
    historyUnreviewedCount: () => record("historyUnreviewedCount", 2) as number,
    // What the module was handed goes into the call's name, so a test sees it (R-3.10.41).
    noteVersions: (note, limit) => record(`noteVersions ${note} ${String(limit)}`, { vault: id, path: note, groups: [], more: false }),
    readVersion: (note, change) => record(`readVersion ${note} ${change}`, { change, path: note, text: "# Old\n" }),
    restoreVersion: (note, change, expected) => record(`restoreVersion ${note} ${change} ${String(expected)}`, { files: [] }),
    deletedNotes: (since) => record(`deletedNotes ${String(since)}`, []),
    undoSince: (request, dryRun) => record(`undoSince ${JSON.stringify(request)} ${String(dryRun)}`, { vault: id, dry_run: dryRun, until: "2026-11-25T10:00:00Z", undone: [], skipped: [] }),
    undoChanges: (changes, dryRun) => record(`undoChanges ${(changes as string[]).join(",")} ${String(dryRun)}`, { vault: id, dry_run: dryRun, until: "2026-11-25T10:00:00Z", undone: [], skipped: [] }),
    capturePreview: (...args) => {
      previews.push(args);
      return record("capturePreview", { title: args[0] });
    },
    applyOps: () => record("applyOps", { files: [] }),
    undo: () => record("undo", { files: [] }),
    // The change id goes into the call's name, so a test sees what the module was handed.
    restore: (change) => record(`restore ${change}`, { files: [] }),
    capture: () => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- vault-wasm throws the core's ApiError as a plain {code, message} value
      throw { code: "invalid", message: "empty" };
    },
    // The root is named after the vault, as session::files names it (R-3.10.14).
    listFolders: (root) => record("listFolders", [{ vault: id, path: root ?? "", name: root === null ? id : root.slice(root.lastIndexOf("/") + 1), folders: [], notes: [] }]),
    conflicts: () => record("conflicts", []),
    // A vault on this device only, unless a test links it: no remote, its sync never started.
    syncRemote: () => record("syncRemote", null),
    syncSetRemote: (server, vaultId, fresh) => record(`syncSetRemote ${server} ${vaultId} ${String(fresh)}`, undefined),
    syncDisconnect: () => record("syncDisconnect", undefined),
    syncStart: (_http, server, vaultId, device, label) => record(`syncStart ${server} ${vaultId} ${device} ${label}`, undefined),
    syncStop: () => record("syncStop", undefined),
    syncRound: (link) => record(`syncRound ${String(link)}`, Promise.resolve({ status: { state: "synced", server: "s", lastSync: 0 }, changed: [], error: null, trace: "t" })) as Promise<unknown>,
    syncStatus: () => record("syncStatus", { state: "local" }),
    syncEvents: () => record("syncEvents", Promise.resolve({ next: () => new Promise(() => undefined) })) as Promise<{ next(): Promise<unknown> }>,
    syncClaim: (op) => record("syncClaim", Promise.resolve({ files: [], op })) as Promise<unknown>,
    flush: () => Promise.resolve({ conflicts: [] }),
    refresh: () => Promise.resolve({ changed: [] }),
    hasPending: () => false,
    walEntries: () => [],
    replay: () => [],
  };
  return vault;
}

export function fakeModule(
  options: { replayed?: unknown[]; conflicts?: string[]; changed?: string[]; foldersChanged?: boolean; failWith?: unknown; refreshFailsFor?: string; refreshFails?: Readonly<Record<string, unknown>> } = {},
) {
  const opened: { id: string; storage: unknown; init: unknown }[] = [];
  const vaults: ReturnType<typeof fakeVault>[] = [];
  const wals: string[] = [];
  const module: WasmModule = {
    parseNote: (path, text) => ({ path, text }),
    procedureCheck: (path, text) => ({ check: path, text }),
    editProcedure: (text, line, op) => ({ text, line, op }),
    editTable: (text, tableLine, op) => ({ text, tableLine, op }),
    newTable: (columns, rows) => `${String(columns)}x${String(rows)}`,
    captureDateOrder: (locale) => (locale === "en-US" ? "mdy" : "dmy"),
    contextText: (text) => ({ kind: "text", text: text.replace(/^- /u, "") }),
    openOpfs: (id) => Promise.resolve({ opfs: id }),
    folderId: (storage) => Promise.resolve((storage as { folderId?: string }).folderId ?? "f0"),
    openVault: (id, storage, opts) => {
      opened.push({ id, storage, init: opts });
      const vault = fakeVault(id);
      vaults.push(vault);
      return Promise.resolve(vault);
    },
    // A stand-in for vault-wasm's merge functions (vault_core::session::merge, tested there and
    // in crates/vault-wasm/js/test/wasm.test.ts): concatenation with the failing vaults named,
    // sorted handles, newest first.
    merge: {
      // The merged answers and the limit, as given, so a test sees what the module was handed.
      searchResults: (results, limit) => ({ merged: results, limit }),
      taskResults: (vaults, texts) => {
        const all = texts.map((text, i) => ({ vault: vaults[i], ...(JSON.parse(text) as { ok: boolean; tasks?: unknown[]; error?: unknown }) }));
        const parsed = all.filter((r) => r.ok);
        const failed = all.filter((r) => !r.ok).map((r) => ({ vault: r.vault, error: r.error }));
        if (parsed.length === 0) return all[0] === undefined ? { ok: true, tasks: [] } : { ok: false, error: all[0].error };
        return { ok: true, tasks: parsed.flatMap((r) => r.tasks ?? []), ...(failed.length > 0 ? { failed } : {}) };
      },
      assignees: (lists) => [...new Set(lists.flat())].sort(),
      history: (lists, limit) => {
        const entries = (lists.flat() as { at: string }[]).sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
        return entries.slice(0, limit ?? entries.length);
      },
    },
    createClient: (vault, walId): ClientLike => {
      wals.push(walId);
      return {
        read: (f) => Promise.resolve().then(() => f(vault)),
        write: (f) =>
          Promise.resolve().then(() => {
            // eslint-disable-next-line @typescript-eslint/only-throw-error -- vault-wasm throws the core's ApiError as a plain {code, message} value
            if (options.failWith !== undefined) throw options.failWith;
            return { result: f(vault), conflicts: options.conflicts ?? [] };
          }),
        refresh: () =>
          options.refreshFails?.[(vault.summary() as { id: string }).id] !== undefined
            ? // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- vault-wasm rejects with the core's ApiError as a plain {code, message} value
              Promise.reject(options.refreshFails[(vault.summary() as { id: string }).id])
            : options.failWith !== undefined || options.refreshFailsFor === (vault.summary() as { id: string }).id
            ? // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- vault-wasm rejects with the core's ApiError as a plain {code, message} value
              Promise.reject(options.failWith ?? { code: "io", message: "permission lapsed" })
            : Promise.resolve({ changed: options.changed ?? [], foldersChanged: options.foldersChanged ?? false }),
        recover: () => Promise.resolve(options.replayed ?? []),
        flush: () => Promise.resolve({ conflicts: options.conflicts ?? [] }),
      };
    },
  };
  return { module, opened, vaults, wals };
}
