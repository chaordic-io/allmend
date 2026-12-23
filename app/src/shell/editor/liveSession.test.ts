// SPDX-License-Identifier: AGPL-3.0-or-later
// A note's live session between two editors (R-3.6.176, R-3.6.177; docs/proposals/app-sync.md
// §3.15, §5): each on its own device with its own copy of the note, their messages relayed as the
// server relays them. What both type shows in both; the writer writes it through the normal save;
// a change from outside the session is taken in and is in the file after the writer's next write
// (never written over); each Ctrl+Z undoes only its own typing; when the session ends the note is
// back to the normal save, and nothing typed is lost.
import { ChangeSet, Compartment, EditorState, Text } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import fc from "fast-check";
import { afterEach, describe, expect, it, vi } from "vitest";
import { yUndoManagerKeymap } from "y-codemirror.next";
import type { CoreApi } from "../../core/api";
import type { LiveNote, LivePresence } from "../../core/live";
import type { ContentHash, CoreEvent, NoteDocument, NotePath, Op, VaultId } from "../../core/types";
import { coauthorsOf, colourOf, LiveSession, LIVE_WRITE_MS, MAX_COAUTHORS, type LiveState } from "./liveSession";
import { bridge } from "./liveText";
import { minimalChange } from "./merge";
import { acquireNote, fromCore, fromTwin, type Member, type SharedNote } from "./sharedNote";

const VAULT = "v" as VaultId;
const PATH = "Plan.md" as NotePath;
const TEXT = "# Plan\n\n- [ ] Book the room\n- [ ] Order lunch\n";

function hashOf(text: string): ContentHash {
  let h = 7;
  for (let i = 0; i < text.length; i += 1) h = (h * 31 + text.charCodeAt(i)) >>> 0;
  return `h-${String(text.length)}-${String(h)}` as ContentHash;
}
const apply = (text: string, changes: ChangeSet) => changes.apply(Text.of(text.split("\n"))).toString();

/** One device's copy of the note, as its core keeps it: writes merge onto the file (R-3.10.6). */
class Device {
  text: string;
  readonly versions = new Map<ContentHash, string>();
  readonly writes: string[] = [];
  /** What each write named of its live session (R-3.6.177), null for a plain one, in order. */
  readonly credits: ({ readonly session: string; readonly coauthors: readonly string[] } | null)[] = [];
  /** Every write fails (the disk is full, say). */
  failWrites = false;
  private readonly listeners = new Set<(event: CoreEvent) => void>();
  private api: CoreApi | null = null;
  constructor(text: string) {
    this.text = text;
    this.versions.set(hashOf(text), text);
  }
  doc(): NoteDocument {
    return { vault: VAULT, text: this.text, hash: hashOf(this.text), parsed: { title: "Plan" } } as unknown as NoteDocument;
  }
  /** The file changes from outside (sync brought another device's change): the editors hear of it. */
  outside(text: string): void {
    this.text = text;
    this.versions.set(hashOf(text), text);
    for (const l of this.listeners) l({ kind: "vaultChanged", vault: VAULT, paths: [PATH] });
  }
  /** The device's core: one per device, so two editors on it share the note (R-3.6.109). */
  core(): CoreApi {
    this.api ??= {
      readNote: () => Promise.resolve(this.doc()),
      applyOps: (_vault: VaultId, ops: readonly Op[]) => {
        if (this.failWrites) return Promise.reject(Object.assign(new Error("io"), { code: "io" }));
        for (const op of ops) {
          if (op.kind !== "write_note" && op.kind !== "write_live_note") continue;
          const base = this.versions.get(op.expected);
          if (base === undefined) return Promise.reject(Object.assign(new Error("conflict"), { code: "conflict" }));
          // The core's merge of the edit onto the file now: never drops either side's text.
          const merged = base === this.text ? op.text : apply(op.text, bridge(base, this.text, textChange(base, op.text)).apply);
          this.text = merged;
          this.versions.set(hashOf(merged), merged);
          this.writes.push(merged);
          this.credits.push(op.kind === "write_live_note" ? { session: op.session, coauthors: op.coauthors } : null);
        }
        return Promise.resolve({ files: [], change: null, next: null, created: null, merges: [], changes: [] } as never);
      },
      subscribe: (listener: (event: CoreEvent) => void) => {
        this.listeners.add(listener);
        return () => this.listeners.delete(listener);
      },
    } as unknown as CoreApi;
    return this.api;
  }
}

function textChange(before: string, after: string): ChangeSet {
  const c = minimalChange(before, after);
  return ChangeSet.of(c === null ? [] : [c], before.length);
}

/** An editor of the note on `device`, wired as NoteEditor wires it. */
function editor(device: Device) {
  const core = device.core();
  const compartment = new Compartment();
  let view: EditorView | null = null;
  const member: Member = {
    view: () => view,
    apply: (next) => {
      const change = minimalChange(view?.state.doc.toString() ?? "", next.text);
      if (change !== null) view?.dispatch({ changes: change, annotations: fromCore.of(true) });
    },
    saveError: () => undefined,
  };
  const note: SharedNote = acquireNote(core, VAULT, PATH, member);
  view = new EditorView({
    parent: document.body,
    state: EditorState.create({
      doc: device.text,
      extensions: [
        compartment.of([]),
        EditorView.updateListener.of((update) => {
          for (const tr of update.transactions) if (tr.docChanged && tr.annotation(fromCore) !== true && tr.annotation(fromTwin) !== true) note.typed(member, tr.changes);
        }),
      ],
    }),
  });
  const states: LiveState[] = [];
  const session = new LiveSession({
    note,
    view: () => view,
    compartment,
    onState: (s) => states.push(s),
    report: (e) => {
      throw e;
    },
    unnamed: "Someone",
  });
  const close = () => {
    const final = note.leave(member);
    session.dispose();
    view?.destroy();
    view = null;
    return final;
  };
  return { device, note, session, states, view: () => view, close, member };
}

type Editor = ReturnType<typeof editor>;

/** Every message relayed, as (from, its type byte). */
const relayed: [string, Uint8Array][] = [];

/**
 * Connects the sessions as the server's relay does: each message to every other, in order
 * (none from a participant in `cut`, whose connection is lost).
 */
function relay(editors: readonly { readonly e: Editor; readonly id: string }[], cut: ReadonlySet<string> = new Set()) {
  const links = new Map<string, LiveNote>();
  for (const { e, id } of editors) {
    const link: LiveNote = {
      participant: id,
      send: (data) => {
        if (cut.has(id)) return;
        const copy = data.slice();
        relayed.push([id, copy]);
        for (const other of editors) if (other.id !== id) queueMicrotask(() => { other.e.session.message(id, copy); });
      },
      release: () => undefined,
    };
    links.set(id, link);
    e.session.connect(link);
  }
  return links;
}

const presence = (id: string, since: number, me: boolean, name: string): LivePresence => ({ participant: id, actor: `user:${id}`, name, note: PATH, since, editor: true, me });

/** Ana opened the note first (the writer), Bo second. */
async function together(ana: Editor, bo: Editor) {
  await Promise.all([ana.note.loaded, bo.note.loaded]);
  relay([
    { e: ana, id: "ana-participant-0001" },
    { e: bo, id: "bo-participant-00001" },
  ]);
  ana.session.peers([presence("ana-participant-0001", 1, true, "ana"), presence("bo-participant-00001", 2, false, "bo")]);
  bo.session.peers([presence("ana-participant-0001", 1, false, "ana"), presence("bo-participant-00001", 2, true, "bo")]);
}

const text = (e: Editor) => e.view()?.state.doc.toString() ?? "";
const live = (e: Editor) => e.session.state().kind === "live";

function typeAt(e: Editor, at: number, insert: string) {
  e.view()?.dispatch({ changes: { from: at, insert } });
}

const opened: Editor[] = [];
function open(device: Device): Editor {
  const e = editor(device);
  opened.push(e);
  return e;
}

/** Ana and Bo, each on a device of their own, in one live session: Ana the writer. */
async function liveTogether(): Promise<{ ana: Editor; bo: Editor }> {
  const ana = open(new Device(TEXT));
  const bo = open(new Device(TEXT));
  await together(ana, bo);
  await vi.waitFor(() => {
    expect(live(ana) && live(bo)).toBe(true);
  });
  return { ana, bo };
}

/** Types `insert` at `at` in `e`'s editor and waits until `seen` holds (another editor, or a file). */
async function typeUntil(e: Editor, at: number, insert: string, seen: () => void, timeout = 1000): Promise<void> {
  typeAt(e, at, insert);
  await vi.waitFor(seen, { timeout });
}

/** Bo is left alone (the others' presence gone): his session ends. */
async function boLeftAlone(bo: Editor): Promise<void> {
  bo.session.peers([]);
  await vi.waitFor(() => {
    expect(bo.session.state().kind).toBe("off");
  });
}

/** Bo types in a session, then Ana (the writer) closes the note: her editor writes the session's text as it closes. */
async function boTypesThenAnaCloses(): Promise<{ ana: Editor; bo: Editor }> {
  const { ana, bo } = await liveTogether();
  await typeUntil(bo, 0, "Bo ", () => {
    expect(text(ana)).toMatch(/^Bo /);
  });
  opened.splice(opened.indexOf(ana), 1);
  expect(await ana.close()).toBe(true);
  expect(ana.device.text).toMatch(/^Bo # Plan/);
  return { ana, bo };
}

/** Sync brings Ana's file to Bo's device, then Bo is left alone: all he typed was written, so he writes nothing. */
async function boSyncedThenAlone(ana: Editor, bo: Editor): Promise<void> {
  bo.device.text = ana.device.text;
  bo.device.versions.set(hashOf(bo.device.text), bo.device.text);
  await boLeftAlone(bo);
  await new Promise((r) => setTimeout(r, 50));
  expect(bo.device.writes).toEqual([]);
  expect(text(bo)).toBe(ana.device.text);
}

afterEach(async () => {
  for (const e of opened.splice(0)) await e.close();
  relayed.splice(0);
  vi.useRealTimers();
});

const ANA = "ana-participant-0001";
const BO = "bo-participant-00001";
const CY = "cy-participant-00001";

/** The peers as `me` hears them: in the order they opened the note. */
function peersFor(me: string, ids: readonly string[]): LivePresence[] {
  return ids.map((id, i) => presence(id, i + 1, id === me, id.slice(0, id.indexOf("-"))));
}

/** The writer's word of what a write held, as each sends it (R-3.6.177). */
function writtenBy(id: string): { hash: string }[] {
  return relayed.filter(([from, data]) => from === id && data[0] === 4).map(([, data]) => JSON.parse(new TextDecoder().decode(data.subarray(1))) as { hash: string });
}

describe("R-3.6.176, R-3.6.177: a live session between two editors", () => {
  it("shows what both type in both, and the writer writes it all through the normal save", async () => {
    const { ana, bo } = await liveTogether();
    expect(ana.session.state()).toMatchObject({ kind: "live", writer: true });
    expect(bo.session.state()).toMatchObject({ kind: "live", writer: false, with: [{ name: "ana" }] });
    typeAt(ana, text(ana).indexOf("room"), "big ");
    typeAt(bo, text(bo).indexOf("lunch"), "a late ");
    await vi.waitFor(() => {
      expect(text(bo)).toBe(text(ana));
    });
    expect(text(ana)).toBe("# Plan\n\n- [ ] Book the big room\n- [ ] Order a late lunch\n");
    // The writer writes the session's text; the follower writes nothing while it runs.
    await vi.waitFor(() => {
      expect(ana.device.text).toBe(text(ana));
    }, { timeout: 4000 });
    expect(bo.device.writes).toEqual([]);
  });

  it("takes in a change from outside the session, which is in the file after the next write", async () => {
    const { ana, bo } = await liveTogether();
    await typeUntil(bo, text(bo).indexOf("room"), "big ", () => {
      expect(text(ana)).toContain("big room");
    });
    // An agent adds a task on another device; sync merges it into the writer's file.
    const file = ana.device.text;
    ana.device.outside(`${file}- [ ] Send the invites\n`);
    await vi.waitFor(() => {
      expect(text(bo)).toContain("Send the invites");
    });
    await typeUntil(bo, 0, "Draft: ", () => {
      expect(ana.device.text).toBe("Draft: # Plan\n\n- [ ] Book the big room\n- [ ] Order lunch\n- [ ] Send the invites\n");
    }, 4000);
    expect(text(bo)).toBe(ana.device.text);
  });

  it("undoes only one's own typing", async () => {
    const { ana, bo } = await liveTogether();
    await typeUntil(ana, 0, "A ", () => {
      expect(text(bo)).toContain("A #");
    });
    await typeUntil(bo, text(bo).length, "B\n", () => {
      expect(text(ana)).toContain("B\n");
    });
    const undo = yUndoManagerKeymap.find((k) => k.key === "Mod-z")?.run;
    const view = bo.view();
    if (undo === undefined || view === null) throw new Error("an undo key");
    undo(view);
    await vi.waitFor(() => {
      expect(text(ana)).toBe(`A ${TEXT}`);
    });
    expect(text(bo)).toBe(`A ${TEXT}`);
  });

  it("ends when one is left: the follower's unwritten typing is written as a normal change", async () => {
    const { bo } = await liveTogether();
    // Bo's last typing never reaches Ana: the connection is lost.
    await boTypesOffline(bo, "bo-participant-00001");
    // Back to the normal save: what Bo types now is saved on Bo's device.
    await typeUntil(bo, 0, "Later ", () => {
      expect(bo.device.text).toMatch(/^Later # Plan/);
    }, 4000);
  });

  it("a follower whose typing the writer wrote writes nothing at the end", async () => {
    const { ana, bo } = await liveTogether();
    await typeUntil(bo, 0, "Bo ", () => {
      expect(ana.device.text).toMatch(/^Bo # Plan/);
    }, 4000);
    // The writer's word that it wrote reaches Bo; sync brings the file to Bo's device.
    await vi.waitFor(() => {
      expect(bo.session.state().kind).toBe("live");
    });
    await new Promise((r) => setTimeout(r, 50));
    await boSyncedThenAlone(ana, bo);
  });

  it("the follower becomes the writer when the writer leaves, and writes what it holds", async () => {
    await boTypesThenAnaCloses();
  });
});

/** Bo's connection is lost (`participant` stays his), he types, is left alone and writes it on his device. */
async function boTypesOffline(bo: Editor, participant: string): Promise<void> {
  bo.session.connect({ participant, send: () => undefined, release: () => undefined });
  typeAt(bo, text(bo).length, "- [ ] Typed offline\n");
  await boLeftAlone(bo);
  await vi.waitFor(() => {
    expect(bo.device.text).toContain("Typed offline");
  });
}

describe("R-3.6.177, §Q16 (a): a session's writes name the session and its co-authors", () => {
  it("names at most as many co-authors as the core and server take: the first who typed, sorted (R-3.9.14)", () => {
    // 65 typists: one more than a write may name, which the core would refuse with every write.
    const typists = Array.from({ length: MAX_COAUTHORS + 1 }, (_, i) => `user:u${String(MAX_COAUTHORS - i).padStart(3, "0")}`);
    const named = coauthorsOf(typists);
    expect(named).toHaveLength(MAX_COAUTHORS);
    expect(named).not.toContain(typists.at(-1));
    fc.assert(
      fc.property(fc.uniqueArray(fc.string({ minLength: 1, maxLength: 8 }).map((s) => `user:${s}`), { maxLength: 3 * MAX_COAUTHORS }), (all) => {
        const got = coauthorsOf(all);
        expect(got).toEqual([...all.slice(0, MAX_COAUTHORS)].sort());
        expect(got.length).toBe(Math.min(all.length, MAX_COAUTHORS));
      }),
    );
  });

  it("names who typed in it, and keeps naming them in the next writer's writes", async () => {
    const { ana, bo } = await liveTogether();
    // Ana typed alone so far: her write names the session and nobody else.
    await typeUntil(ana, 0, "A ", () => {
      expect(ana.device.text).toMatch(/^A # Plan/);
    }, 4000);
    const first = ana.device.credits.at(-1);
    expect(first).toEqual({ session: expect.stringMatching(/^[A-Za-z0-9]{22}$/) as unknown, coauthors: [] });
    // Bo types: the writer's next write names him.
    await typeUntil(bo, text(bo).length, "- [ ] By Bo\n", () => {
      expect(ana.device.text).toContain("By Bo");
    }, 4000);
    expect(ana.device.credits.at(-1)).toEqual({ session: first?.session, coauthors: [`user:${BO}`] });
    expect(bo.device.writes).toEqual([]);
    // Bo's last typing never reaches Ana (the connection is lost): when he is left alone, he
    // writes it under the same session, naming Ana, whose typing he received.
    await boTypesOffline(bo, BO);
    expect(bo.device.credits).toEqual([{ session: first?.session, coauthors: [`user:${ANA}`] }]);
  }, 15_000);

  it("a write after the session ends names no session", async () => {
    const { ana, bo } = await liveTogether();
    await boLeftAlone(bo);
    await vi.waitFor(() => {
      expect(ana.session.state().kind).toBe("live");
    });
    ana.session.peers([]);
    await vi.waitFor(() => {
      expect(ana.session.state().kind).toBe("off");
    });
    const before = ana.device.credits.length;
    await typeUntil(ana, 0, "Alone ", () => {
      expect(ana.device.text).toMatch(/^Alone /);
    }, 4000);
    expect(ana.device.credits.slice(before)).toEqual([null]);
  }, 15_000);
});

describe("R-3.6.176, R-3.6.177: more participants, failures and the session's edges", () => {
  it("with three, the next participant writes when the writer leaves before the others joined", async () => {
    const ana = open(new Device(TEXT));
    const bo = open(new Device(TEXT));
    const cy = open(new Device(TEXT));
    await Promise.all([ana.note.loaded, bo.note.loaded, cy.note.loaded]);
    // Ana's connection is lost: her session's text never reaches the others.
    relay([{ e: ana, id: ANA }, { e: bo, id: BO }, { e: cy, id: CY }], new Set([ANA]));
    for (const [e, id] of [[ana, ANA], [bo, BO], [cy, CY]] as const) e.session.peers(peersFor(id, [ANA, BO, CY]));
    await vi.waitFor(() => {
      expect([bo, cy].map((e) => e.session.state().kind)).toEqual(["joining", "joining"]);
    });
    // Ana's presence goes: Bo opened the note first of those left.
    bo.session.peers(peersFor(BO, [BO, CY]));
    cy.session.peers(peersFor(CY, [BO, CY]));
    await vi.waitFor(() => {
      expect(bo.session.state()).toMatchObject({ kind: "live", writer: true });
      expect(cy.session.state()).toMatchObject({ kind: "live", writer: false });
    });
    await typeUntil(cy, 0, "Cy ", () => {
      expect(text(bo)).toBe(`Cy ${TEXT}`);
    });
    expect(text(cy)).toBe(text(bo));
  });

  it("starts once however often the peers are told while the editor's text is saved first", async () => {
    const ana = open(new Device(TEXT));
    const bo = open(new Device(TEXT));
    await Promise.all([ana.note.loaded, bo.note.loaded]);
    relay([{ e: ana, id: ANA }, { e: bo, id: BO }]);
    // Unsaved typing: the session saves it before it starts.
    typeAt(ana, 0, "Draft ");
    bo.session.peers(peersFor(BO, [ANA, BO]));
    // The hub tells the session twice in a row (presence, then the names it loaded).
    ana.session.peers(peersFor(ANA, [ANA, BO]));
    ana.session.peers(peersFor(ANA, [ANA, BO]));
    await vi.waitFor(() => {
      expect(live(ana) && live(bo)).toBe(true);
    });
    await new Promise((r) => setTimeout(r, 50));
    expect(text(bo)).toBe(`Draft ${TEXT}`);
    expect(text(ana)).toBe(text(bo));
    // One session document: one seed of the text.
    expect(relayed.filter(([from, data]) => from === ANA && data[0] === 1)).toHaveLength(1);
  });

  it("a writer that leaves at once tells the others what its last write held, so theirs is covered", async () => {
    // Ana closes the note before her next write was due.
    const { ana, bo } = await boTypesThenAnaCloses();
    expect(ana.device.writes).toHaveLength(1);
    expect(writtenBy(ANA).map((w) => w.hash)).toEqual([hashOf(ana.device.text)]);
    // Sync brings Ana's file to Bo's device; Bo, alone now, has nothing of his own to write.
    await new Promise((r) => setTimeout(r, 20));
    await boSyncedThenAlone(ana, bo);
  }, LIVE_WRITE_MS * 3);

  it("E13: closing during a session whose last write fails keeps the text for when the note opens again", async () => {
    const { ana } = await liveTogether();
    typeAt(ana, 0, "Kept ");
    ana.device.failWrites = true;
    opened.splice(opened.indexOf(ana), 1);
    expect(await ana.close()).toBe(false);
    expect(ana.device.text).toBe(TEXT);
    ana.device.failWrites = false;
    const again = open(ana.device);
    await again.note.loaded;
    expect(again.note.takeUnsaved()).toEqual({ text: `Kept ${TEXT}`, expected: hashOf(TEXT) });
  });

  it("starts the session its peers call for once the note's second editor closes", async () => {
    const device = new Device(TEXT);
    const ana = open(device);
    const twin = open(device);
    const bo = open(new Device(TEXT));
    expect(twin.note).toBe(ana.note);
    await together(ana, bo);
    await new Promise((r) => setTimeout(r, 50));
    // Two panes of one page show the note: no session (R-3.6.176).
    expect(ana.session.state().kind).toBe("off");
    opened.splice(opened.indexOf(twin), 1);
    await twin.close();
    await vi.waitFor(() => {
      expect(live(ana) && live(bo)).toBe(true);
    });
  });

  it("draws another participant's cursor with their name, in their colour", async () => {
    const { ana, bo } = await liveTogether();
    const at = text(ana).indexOf("room");
    ana.view()?.dispatch({ selection: { anchor: at, head: at + 4 } });
    await vi.waitFor(() => {
      expect(bo.view()?.dom.querySelector(".cm-liveCaret .cm-liveName")?.textContent).toBe("ana");
    });
    const caret = bo.view()?.dom.querySelector(".cm-liveCaret");
    expect(caret?.className).toContain(`cm-liveColour${String(colourOf(ANA))}`);
    expect(caret?.getAttribute("aria-hidden")).toBe("true");
    expect(bo.view()?.dom.querySelector(".cm-liveSelection")?.textContent).toBe("room");
  });

  it("gives each participant one of six colours, the same each time", () => {
    fc.assert(
      fc.property(fc.string({ minLength: 16, maxLength: 64 }), (id) => {
        const colour = colourOf(id);
        expect(colour).toBeGreaterThanOrEqual(0);
        expect(colour).toBeLessThan(6);
        expect(colourOf(id)).toBe(colour);
      }),
    );
  });
});

describe("R-3.9.16: a session restarted after relays may have been lost", () => {
  /** Ana and Bo have each typed and see the same text; then `who` hears `resync` (its session restarts). */
  async function restartedAfterTyping(who: (e: { ana: Editor; bo: Editor }) => Editor): Promise<{ ana: Editor; bo: Editor }> {
    const both = await liveTogether();
    const { ana, bo } = both;
    await typeUntil(ana, 0, "A ", () => {
      expect(text(bo)).toBe(`A ${TEXT}`);
    });
    await typeUntil(bo, text(bo).length, "B\n", () => {
      expect(text(ana)).toBe(`A ${TEXT}B\n`);
    });
    const restarted = who(both);
    const before = restarted.states.length;
    restarted.session.restart();
    // The session ended and started again (not merely kept on).
    await vi.waitFor(() => {
      expect(restarted.states.slice(before).map((s) => s.kind)).toContain("off");
    });
    await vi.waitFor(() => {
      expect(live(ana) && live(bo)).toBe(true);
    });
    await new Promise((r) => setTimeout(r, 50));
    // One copy of the text in both editors: never the session's text seeded twice.
    expect(text(ana)).toBe(`A ${TEXT}B\n`);
    expect(text(bo)).toBe(text(ana));
    expect(ana.session.state()).toMatchObject({ kind: "live", writer: true });
    expect(bo.session.state()).toMatchObject({ kind: "live", writer: false });
    // Typing on either side reaches the other afterwards, and the writer writes it.
    await typeUntil(bo, 0, "Bo ", () => {
      expect(text(ana)).toBe(`Bo A ${TEXT}B\n`);
    });
    await typeUntil(ana, text(ana).length, "Ana\n", () => {
      expect(text(bo)).toBe(`Bo A ${TEXT}B\nAna\n`);
    });
    await vi.waitFor(() => {
      expect(ana.device.text).toBe(`Bo A ${TEXT}B\nAna\n`);
    }, { timeout: 4000 });
    return both;
  }

  it("the writer restarting starts the session again for the others too, with one copy of the text", async () => {
    await restartedAfterTyping(({ ana }) => ana);
    // The session started again for Bo: he asked for its text afresh.
    expect(relayed.filter(([from, data]) => from === BO && data[0] === 0).length).toBeGreaterThanOrEqual(2);
  }, LIVE_WRITE_MS * 4);

  it("a follower restarting rejoins the session it left, with one copy of the text", async () => {
    await restartedAfterTyping(({ bo }) => bo);
  }, LIVE_WRITE_MS * 4);
});

describe("R-3.6.177: an outside change during a session is in the file after the next write", () => {
  it("holds for any change on any line while both type", async () => {
    await fc.assert(
      fc.asyncProperty(fc.nat({ max: 3 }), fc.stringMatching(/^[A-Z]{1,6}$/), fc.nat({ max: 3 }), fc.nat({ max: 3 }), async (line, words, anaLine, boLine) => {
        const { ana, bo } = await liveTogether();
        const lineStart = (t: string, n: number) => t.split("\n").slice(0, n).join("\n").length + (n > 0 ? 1 : 0);
        typeAt(ana, lineStart(text(ana), anaLine), "a");
        typeAt(bo, lineStart(text(bo), boLine), "b");
        const file = ana.device.text;
        ana.device.outside(file.slice(0, lineStart(file, line)) + `${words}\n` + file.slice(lineStart(file, line)));
        await vi.waitFor(
          () => {
            expect(ana.device.text).toContain(`${words}\n`);
            expect(ana.device.text).toContain("a");
            expect(ana.device.text).toContain("b");
            expect(text(bo)).toBe(ana.device.text);
          },
          { timeout: 5000 },
        );
        for (const e of opened.splice(0)) await e.close();
      }),
      { numRuns: 8 },
    );
  }, 60_000);
});
