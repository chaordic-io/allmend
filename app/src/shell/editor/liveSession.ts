// SPDX-License-Identifier: AGPL-3.0-or-later
// A note's live session (R-3.6.176, R-3.6.177; docs/proposals/app-sync.md §3.15, §Q16 (a)): when
// a second person who may write has the note open, the editor turns into a Yjs session with them.
// The file stays the truth: the participant who opened the note first (the writer) writes the
// session's text through the normal save every few seconds and when the session ends, and takes
// in changes that reach the note from outside the session as edits (./liveText.ts). The others
// (followers) write nothing while it runs; when it ends for them, they write their own typing the
// writer's last write doesn't hold yet as a normal change, merged by the core. A session never
// blocks editing: when the relay fails or someone leaves, the editor keeps its text and the note
// is back to the normal save and merge. Each person's Ctrl+Z undoes only their own typing. Every
// write of a session names the session (an id the writer puts in the session's document, so a
// writer who takes over writes under the same one) and everyone else whose typing this page
// received in it, so Changes names them all and undoes the session as a whole.
//
// The messages between participants (relayed by the server, R-3.9.16) start with a type byte:
// SYNC1 (a state vector: "send me what I lack"), SYNC2 and UPDATE (Yjs updates), CURSOR (where
// the sender's selection is, as relative positions), WRITTEN (the writer wrote the session's
// text: its hash and the state vector it held) and RESET (the writer started the session afresh,
// with a new document: the others start again too, R-3.9.16).
import { ChangeSet, type Compartment, Prec, RangeSetBuilder, StateEffect, StateField, type Extension } from "@codemirror/state";
import { Decoration, EditorView, keymap, WidgetType, type DecorationSet } from "@codemirror/view";
import { yCollab, yUndoManagerKeymap } from "y-codemirror.next";
import * as Y from "yjs";
import type { ContentHash } from "../../core/types";
import { fromBase64, newParticipant, toBase64, type LiveNote, type LiveNoteHost, type LivePresence } from "../../core/live";
import { bridge } from "./liveText";
import { asEditorText, fromCore, type LiveCredit, type LiveHooks, type SharedNote } from "./sharedNote";
import type { Unsaved } from "./unsaved";

/** The longest typing waits before the writer writes it (R-3.6.177: every few seconds). */
export const LIVE_WRITE_MS = 2000;

/** The most co-authors a write may name, as the core and the server allow (R-3.9.14). */
export const MAX_COAUTHORS = 64;

/**
 * What a session's write names of who typed in it (R-3.6.177), sorted: the first `MAX_COAUTHORS`
 * in the order their typing reached this page, so a session of more people still writes its text
 * rather than being refused (assumed 2026-12-23, not confirmed: the first 64 who typed).
 */
export function coauthorsOf(typists: Iterable<string>): string[] {
  return [...typists].slice(0, MAX_COAUTHORS).sort();
}
/** How often a participant waiting for the session's text asks again. */
export const JOIN_RETRY_MS = 3000;
/** How long a moved selection waits before it is sent. */
const CURSOR_MS = 80;

const SYNC1 = 0;
const SYNC2 = 1;
const UPDATE = 2;
const CURSOR = 3;
const WRITTEN = 4;
const RESET = 5;

/** Where the session's document keeps its id (R-3.6.177): a map beside the note's text. */
const SESSION_MAP = "session";
const SESSION_ID = "id";

/** Origins of changes to the session's document that are nobody's typing (never undone by Ctrl+Z). */
const REMOTE = Symbol("remote");
const SEED = Symbol("seed");
const BRIDGE = Symbol("bridge");

/** Where this editor is in its note's session. */
type Role = "off" | "joining" | "writer" | "follower";

/** What the editor shows of the session. */
export type LiveState =
  | { readonly kind: "off" }
  | { readonly kind: "joining"; readonly with: readonly LivePresence[] }
  | { readonly kind: "live"; readonly writer: boolean; readonly with: readonly LivePresence[] };

function message(type: number, payload: Uint8Array): Uint8Array {
  const out = new Uint8Array(payload.length + 1);
  out[0] = type;
  out.set(payload, 1);
  return out;
}

const utf8 = new TextEncoder();
const fromUtf8 = new TextDecoder();

/** Another participant's selection, drawn in the text with their name (R-3.6.176). */
interface Cursor {
  readonly anchor: number;
  readonly head: number;
  readonly name: string;
  /** Which of the six colours. */
  readonly colour: number;
}

const setCursors = StateEffect.define<readonly Cursor[]>();

class CaretWidget extends WidgetType {
  readonly name: string;
  readonly colour: number;
  constructor(name: string, colour: number) {
    super();
    this.name = name;
    this.colour = colour;
  }
  override eq(other: CaretWidget): boolean {
    return other.name === this.name && other.colour === this.colour;
  }
  toDOM(): HTMLElement {
    const caret = document.createElement("span");
    caret.className = `cm-liveCaret cm-liveColour${String(this.colour)}`;
    // Not the note's text: a screen reader reading the line never reads the name into it.
    caret.setAttribute("aria-hidden", "true");
    const label = document.createElement("span");
    label.className = "cm-liveName";
    label.textContent = this.name;
    caret.append(label);
    return caret;
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

const cursorField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    let next = value.map(tr.changes);
    for (const effect of tr.effects) {
      if (!effect.is(setCursors)) continue;
      const length = tr.state.doc.length;
      const marks: { from: number; to: number; deco: Decoration }[] = [];
      for (const c of effect.value) {
        const head = Math.min(c.head, length);
        const anchor = Math.min(c.anchor, length);
        const [from, to] = anchor < head ? [anchor, head] : [head, anchor];
        if (from < to) marks.push({ from, to, deco: Decoration.mark({ class: `cm-liveSelection cm-liveColour${String(c.colour)}` }) });
        marks.push({ from: head, to: head, deco: Decoration.widget({ widget: new CaretWidget(c.name, c.colour), side: 1 }) });
      }
      marks.sort((a, b) => a.from - b.from || a.to - b.to);
      const builder = new RangeSetBuilder<Decoration>();
      for (const m of marks) builder.add(m.from, m.to, m.deco);
      next = builder.finish();
    }
    return next;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/** The six colours of others' cursors: classes, so no inline style is needed (R-3.6.40). */
const COLOURS = ["#2f6fdd", "#c2410c", "#15803d", "#a21caf", "#b45309", "#0e7490"];
const cursorTheme = EditorView.baseTheme(
  Object.fromEntries([
    [".cm-liveCaret", { position: "relative", borderLeft: "2px solid", marginLeft: "-1px", marginRight: "-1px" }],
    [".cm-liveName", { position: "absolute", top: "-1.3em", left: "-2px", fontSize: "0.75em", lineHeight: "1.2", padding: "0 3px", borderRadius: "3px", color: "white", whiteSpace: "nowrap", pointerEvents: "none", userSelect: "none" }],
    ...COLOURS.flatMap((colour, i) => [
      [`.cm-liveCaret.cm-liveColour${String(i)}`, { borderLeftColor: colour }],
      [`.cm-liveColour${String(i)} .cm-liveName`, { backgroundColor: colour }],
      [`.cm-liveSelection.cm-liveColour${String(i)}`, { backgroundColor: `${colour}33` }],
    ]),
  ]) as Record<string, Record<string, string>>,
);

/** A participant's colour, the same on every screen. */
export function colourOf(participant: string): number {
  let h = 0;
  for (let i = 0; i < participant.length; i += 1) h = (h * 31 + participant.charCodeAt(i)) >>> 0;
  return h % COLOURS.length;
}

/** What a session needs of its editor. */
export interface LiveSessionOptions {
  readonly note: SharedNote;
  /** The editor's view, while it has one. */
  readonly view: () => EditorView | null;
  /** The compartment the session's extensions go in. */
  readonly compartment: Compartment;
  /** Hears what to show: off, waiting for the session's text, or live. */
  readonly onState: (state: LiveState) => void;
  /** An internal error, reported (R-3.6.35). */
  readonly report: (error: unknown) => void;
  /** How the note is named to others when it has no name (never shown here). */
  readonly unnamed: string;
}

/** One note's live session in one editor; the hub (core/live.ts) tells it who is there. */
export class LiveSession implements LiveNoteHost {
  private readonly opts: LiveSessionOptions;
  private link: LiveNote | null = null;
  private role: Role = "off";
  private peersNow: readonly LivePresence[] = [];
  private doc: Y.Doc | null = null;
  private text: Y.Text | null = null;
  private undo: Y.UndoManager | null = null;
  /** Serialises the session's starts, writes, re-reads and ends. */
  private chain: Promise<unknown> = Promise.resolve();
  /** Writer: the text last written (or read), its hash, and what was typed on it since. */
  private base = "";
  private baseHash: ContentHash | null = null;
  private since = ChangeSet.empty(0);
  private bridging = false;
  /** Follower: the note's hash when it joined, and the writer's last write it heard of. */
  private joinHash: ContentHash | null = null;
  private written: { readonly hash: ContentHash; readonly sv: Uint8Array } | null = null;
  private joinTimer: ReturnType<typeof setInterval> | null = null;
  private cursorTimer: ReturnType<typeof setTimeout> | null = null;
  private readonly cursors = new Map<string, { anchor: Y.RelativePosition; head: Y.RelativePosition }>();
  /** The others whose typing reached this page in the session's document (`user:<id>`): its writes' co-authors. */
  private typists = new Set<string>();
  private ended = false;
  /**
   * The writer started a new session document (RESET): what this page holds is of the old one, so
   * nothing more is taken in or given out from it until it has started again.
   */
  private stale = false;
  /** Whether a step deciding the role from the peers now waits in the chain (one at a time). */
  private settleQueued = false;
  /** The session's end as the editor closes, until its last write went out (the link is kept till then). */
  private leaving: Promise<unknown> | null = null;
  private readonly stopMembers: () => void;

  constructor(opts: LiveSessionOptions) {
    this.opts = opts;
    // Another editor of the note opened or closed: a session runs only in a note's one editor.
    this.stopMembers = opts.note.onMembers(() => {
      if (!this.ended && this.link !== null) this.peers(this.peersNow);
    });
  }

  /** The hub's handle of the shown note (null: not shown, so no session). */
  connect(link: LiveNote | null): void {
    // Closing: the link stays until the last write's word went out, then it is released.
    if (this.leaving !== null) return;
    if (this.link !== null && this.link !== link) {
      this.link.release();
      this.peers([]);
    }
    this.link = link;
  }

  /** The current state, as `onState` last said it. */
  state(): LiveState {
    if (this.role === "off") return { kind: "off" };
    const others = this.peersNow.filter((p) => !p.me);
    if (this.role === "joining") return { kind: "joining", with: others };
    return { kind: "live", writer: this.role === "writer", with: others };
  }

  /** The role now: read through a call, as a wait can change it, which a narrowed field would hide. */
  private now(): Role {
    return this.role;
  }

  private tell(): void {
    this.opts.onState(this.state());
  }

  private queue<T>(step: () => Promise<T>): Promise<T> {
    const run = this.chain.then(step, step);
    this.chain = run.catch((error: unknown) => {
      this.opts.report(error);
    });
    return run;
  }

  // The hub's side (LiveNoteHost).

  peers(peers: readonly LivePresence[]): void {
    if (this.ended) return;
    this.peersNow = peers;
    // Who is gone has no cursor any more.
    for (const participant of [...this.cursors.keys()]) if (!peers.some((p) => p.participant === participant)) this.cursors.delete(participant);
    this.settleLater();
    this.drawCursors();
    this.tell();
  }

  /** Relays may have been lost (R-3.9.16): the session ends and starts again from who is there now. */
  restart(): void {
    if (this.ended) return;
    void this.queue(async () => {
      if (this.role === "off") return;
      await this.end(false);
      await this.settle();
    });
  }

  /**
   * The writer's session document is new (it started again): a document built from the old one
   * must not take in the new one's text, which would then show twice, so this page ends its
   * session and joins afresh. A page still joining with nothing yet just waits for the new text.
   */
  private reset(): void {
    const doc = this.doc;
    if (this.stale || doc === null) return;
    const held = Y.decodeStateVector(Y.encodeStateVector(doc)).size > 0;
    if (this.role !== "follower" && !(this.role === "joining" && held)) return;
    this.stale = true;
    this.restart();
  }

  /** The role the peers now call for. */
  private wanted(): "off" | "writer" | "follower" {
    const peers = this.peersNow;
    const me = peers.find((p) => p.me);
    const active = !this.ended && me !== undefined && peers.length >= 2 && this.link !== null && this.opts.note.single();
    return !active ? "off" : peers[0]?.me === true ? "writer" : "follower";
  }

  /**
   * Queues one step that brings the role to what the peers call for when it runs (never what they
   * called for when it was queued: they may have changed while an earlier step waited).
   */
  private settleLater(): void {
    if (this.settleQueued) return;
    this.settleQueued = true;
    void this.queue(async () => {
      this.settleQueued = false;
      await this.settle();
    });
  }

  private async settle(): Promise<void> {
    const wanted = this.wanted();
    const role = this.role;
    if (wanted === "off") {
      if (role !== "off") await this.end(false);
    } else if (role === "off") {
      await this.start(wanted);
    } else if (wanted === "writer" && role === "follower") {
      await this.promote();
    } else if (wanted === "writer" && role === "joining") {
      // The writer left before this page got the session's text (R-3.6.177): it writes now,
      // seeding the session from its own text, saved first.
      await this.end(false);
      await this.start("writer");
    } else if (wanted === "follower" && role === "writer") {
      // Someone opened it earlier after all (another replica's word came late): they write.
      await this.end(false);
      await this.start("follower");
    }
  }

  message(from: string, data: Uint8Array): void {
    const doc = this.doc;
    if (doc === null || this.ended) return;
    const type = data[0];
    const payload = data.subarray(1);
    if (type === RESET) {
      this.reset();
      return;
    }
    if (this.stale) return;
    if (type === SYNC1) {
      // Only who holds the session's text answers: a follower still joining has nothing to give.
      if (this.role === "writer" || this.role === "follower") this.send(SYNC2, Y.encodeStateAsUpdate(doc, payload));
    } else if (type === SYNC2 || type === UPDATE) {
      // An update to a page in the session is someone's typing (a writer's seed reaches a page
      // still joining, so a seed alone never makes a co-author of its sender).
      if (type === UPDATE && (this.role === "writer" || this.role === "follower")) this.typed(from);
      Y.applyUpdate(doc, payload, REMOTE);
      if (this.role === "joining" && type === SYNC2) void this.queue(() => this.joined());
      this.drawCursors();
    } else if (type === CURSOR) {
      const raw = JSON.parse(fromUtf8.decode(payload)) as { anchor?: unknown; head?: unknown };
      if (typeof raw.anchor !== "string" || typeof raw.head !== "string") {
        this.cursors.delete(from);
      } else {
        this.cursors.set(from, { anchor: Y.decodeRelativePosition(fromBase64(raw.anchor)), head: Y.decodeRelativePosition(fromBase64(raw.head)) });
      }
      this.drawCursors();
    } else if (type === WRITTEN) {
      const raw = JSON.parse(fromUtf8.decode(payload)) as { hash?: unknown; sv?: unknown };
      if (typeof raw.hash === "string" && typeof raw.sv === "string") this.written = { hash: raw.hash as ContentHash, sv: fromBase64(raw.sv) };
    }
  }

  /** `from`'s typing reached this page: they are a co-author of its writes (never this person themself). */
  private typed(from: string): void {
    const actor = this.peersNow.find((p) => p.participant === from)?.actor;
    const mine = this.peersNow.find((p) => p.me)?.actor;
    if (actor !== undefined && actor !== mine && actor.startsWith("user:")) this.typists.add(actor);
  }

  /** What this page's writes in the session name (R-3.6.177): undefined when it holds no session's document. */
  private credit(): LiveCredit | undefined {
    const id: unknown = this.doc?.getMap(SESSION_MAP).get(SESSION_ID);
    return typeof id === "string" ? { session: id, coauthors: coauthorsOf(this.typists) } : undefined;
  }

  private send(type: number, payload: Uint8Array): void {
    this.link?.send(message(type, payload));
  }

  // Starting and joining.

  private makeDoc(): Y.Doc {
    const doc = new Y.Doc();
    this.doc = doc;
    this.stale = false;
    this.typists = new Set();
    this.text = doc.getText("note");
    // What this page typed goes to the others; what came from them does not go back.
    doc.on("update", (update: Uint8Array, origin: unknown) => {
      if (origin !== REMOTE && this.doc === doc) this.send(UPDATE, update);
    });
    return doc;
  }

  /** Saves what the editor holds the normal way, before the session takes the text over. */
  private async saveFirst(): Promise<void> {
    const note = this.opts.note;
    for (let tries = 0; note.dirty() && tries < 3; tries += 1) if (!(await note.save())) return;
  }

  private async start(role: "writer" | "follower"): Promise<void> {
    const view = this.opts.view();
    if (view === null || this.ended || this.role !== "off") return;
    await this.saveFirst();
    // The peers may have changed while the text was saved (or the editor closed: `wanted` is off
    // then): a later step settles that.
    if (this.now() !== "off" || this.wanted() !== role || this.opts.view() !== view) return;
    const doc = this.makeDoc();
    if (role === "writer") {
      // A new session document: whoever holds one built from an earlier writer's starts again
      // (R-3.9.16). Said before the seed goes out, so nobody takes the seed into an old document.
      this.send(RESET, new Uint8Array());
      const text = view.state.doc.toString();
      doc.transact(() => {
        this.text?.insert(0, text);
        // The session's id travels with its document, so whoever writes next writes under it.
        doc.getMap(SESSION_MAP).set(SESSION_ID, newParticipant());
      }, SEED);
      this.base = text;
      this.baseHash = this.opts.note.hash;
      this.since = ChangeSet.empty(text.length);
      this.role = "writer";
      this.bind(view);
      this.opts.note.setLive(this.writerHooks());
      // Anyone who asked before this page held the text hears it now.
      this.send(SYNC2, Y.encodeStateAsUpdate(doc));
    } else {
      this.role = "joining";
      const ask = () => {
        this.send(SYNC1, Y.encodeStateVector(doc));
      };
      ask();
      this.joinTimer = setInterval(ask, JOIN_RETRY_MS);
    }
    this.tell();
  }

  /** A follower got the session's text: the editor shows it from now on. */
  private async joined(): Promise<void> {
    const view = this.opts.view();
    const text = this.text;
    if (this.role !== "joining" || view === null || text === null) return;
    if (this.joinTimer !== null) clearInterval(this.joinTimer);
    this.joinTimer = null;
    // What was typed while joining is saved first: it reaches the session as an outside change.
    await this.saveFirst();
    if (this.now() !== "joining") return;
    const current = view.state.doc.toString();
    const shared = text.toJSON();
    if (current !== shared) view.dispatch({ changes: { from: 0, to: current.length, insert: shared }, annotations: fromCore.of(true) });
    this.joinHash = this.opts.note.hash;
    this.role = "follower";
    this.bind(view);
    this.opts.note.setLive(this.followerHooks());
    this.tell();
  }

  private bind(view: EditorView): void {
    const text = this.text;
    if (text === null) return;
    const undo = new Y.UndoManager(text, { trackedOrigins: new Set() });
    this.undo = undo;
    const extensions: Extension[] = [
      yCollab(text, null, { undoManager: undo }),
      // Ctrl+Z undoes this person's own typing only (§Q16 (a)), before the editor's own history.
      Prec.high(keymap.of(yUndoManagerKeymap)),
      cursorField,
      cursorTheme,
      EditorView.updateListener.of((update) => {
        if (update.selectionSet || update.docChanged) this.cursorMoved();
      }),
    ];
    view.dispatch({ effects: this.opts.compartment.reconfigure(extensions) });
  }

  private unbind(): void {
    const view = this.opts.view();
    if (view !== null) view.dispatch({ effects: [this.opts.compartment.reconfigure([]), setCursors.of([])] });
    if (this.joinTimer !== null) clearInterval(this.joinTimer);
    this.joinTimer = null;
    if (this.cursorTimer !== null) clearTimeout(this.cursorTimer);
    this.cursorTimer = null;
    this.undo?.destroy();
    this.undo = null;
    this.doc?.destroy();
    this.doc = null;
    this.text = null;
    this.cursors.clear();
  }

  // Cursors.

  private cursorMoved(): void {
    if (this.cursorTimer !== null) return;
    this.cursorTimer = setTimeout(() => {
      this.cursorTimer = null;
      const view = this.opts.view();
      const text = this.text;
      if (view === null || text === null) return;
      const { anchor, head } = view.state.selection.main;
      const rel = (pos: number) => toBase64(Y.encodeRelativePosition(Y.createRelativePositionFromTypeIndex(text, Math.min(pos, text.length))));
      this.send(CURSOR, utf8.encode(JSON.stringify({ anchor: rel(anchor), head: rel(head) })));
    }, CURSOR_MS);
  }

  private drawCursors(): void {
    const view = this.opts.view();
    const doc = this.doc;
    if (view === null || doc === null || (this.role !== "writer" && this.role !== "follower")) return;
    const drawn: Cursor[] = [];
    for (const [participant, c] of this.cursors) {
      const peer = this.peersNow.find((p) => p.participant === participant);
      const anchor = Y.createAbsolutePositionFromRelativePosition(c.anchor, doc);
      const head = Y.createAbsolutePositionFromRelativePosition(c.head, doc);
      if (peer === undefined || anchor === null || head === null) continue;
      drawn.push({ anchor: anchor.index, head: head.index, name: peer.name ?? this.opts.unnamed, colour: colourOf(participant) });
    }
    // Drawn after the update in progress, if any (a remote change arriving mid-update).
    queueMicrotask(() => {
      if (this.opts.view() === view && this.doc === doc) view.dispatch({ effects: setCursors.of(drawn) });
    });
  }

  // The writer: the session's text through the normal save, and outside changes taken in.

  private writerHooks(): LiveHooks {
    return {
      maxWaitMs: LIVE_WRITE_MS,
      typed: (changes) => {
        if (!this.bridging && changes.length === this.since.newLength) this.since = this.since.compose(changes);
      },
      save: () => this.queue(() => this.write()),
      refresh: () => this.queue(() => this.takeOutside()),
      leave: () => this.leave(),
    };
  }

  /** Applies a change from outside the session to its text, as nobody's typing. */
  private applyOutside(changes: ChangeSet): void {
    const text = this.text;
    const doc = this.doc;
    if (text === null || doc === null || changes.empty) return;
    this.bridging = true;
    try {
      doc.transact(() => {
        changes.iterChanges((fromA, toA, fromB, _toB, inserted) => {
          if (toA > fromA) text.delete(fromB, toA - fromA);
          if (inserted.length > 0) text.insert(fromB, inserted.toString());
        });
      }, BRIDGE);
    } finally {
      this.bridging = false;
    }
  }

  /** The text now: the editor's while it has one, else the session document's (after the editor closed). */
  private current(): string | null {
    return this.opts.view()?.state.doc.toString() ?? this.text?.toJSON() ?? null;
  }

  /** Writes the session's text (R-3.6.177), taking in what the core merged into it. */
  private async write(): Promise<boolean> {
    const note = this.opts.note;
    const text = this.current();
    const doc = this.doc;
    if (text === null || doc === null || this.baseHash === null) return false;
    const sv = Y.encodeStateVector(doc);
    const [oldBase, oldSince, expected] = [this.base, this.since, this.baseHash];
    this.base = text;
    this.since = ChangeSet.empty(text.length);
    const fresh = await note.writeLive(text, expected, this.credit());
    if (fresh === null) {
      // Not written: still the old base, with everything typed since.
      this.base = oldBase;
      this.since = oldSince.compose(this.since);
      return false;
    }
    this.landed(asEditorText(fresh.text), fresh.hash);
    this.send(WRITTEN, utf8.encode(JSON.stringify({ hash: fresh.hash, sv: toBase64(sv) })));
    return true;
  }

  /** The file holds `text` (hash `hash`) now: what it has beyond the base is taken in. */
  private landed(text: string, hash: ContentHash): void {
    if (text !== this.base) {
      const taken = bridge(this.base, text, this.since);
      this.applyOutside(taken.apply);
      this.since = taken.since;
    }
    this.base = text;
    this.baseHash = hash;
    this.opts.note.hash = hash;
  }

  /** A change reached the note from outside the session (R-3.6.177): taken in, never overwritten. */
  private async takeOutside(): Promise<void> {
    const note = this.opts.note;
    if (this.role !== "writer") return;
    const read = await note.reread();
    if (read.hash === this.baseHash || this.now() !== "writer") return;
    this.landed(asEditorText(read.text), read.hash);
    if (!this.since.empty) note.scheduleSave(false);
  }

  /** A follower becomes the writer (the writer left): it writes what it holds, merged by the core. */
  private async promote(): Promise<void> {
    if (this.role !== "follower") return;
    this.role = "writer";
    this.baseHash = this.written?.hash ?? this.joinHash;
    this.opts.note.setLive(this.writerHooks());
    if (!(await this.write()) && this.joinHash !== null && this.baseHash !== this.joinHash) {
      this.baseHash = this.joinHash;
      await this.write();
    }
    this.tell();
  }

  // Followers.

  private followerHooks(): LiveHooks {
    return {
      maxWaitMs: null,
      // The writer writes; a follower's own typing reaches the file through it (or at the end).
      typed: () => undefined,
      save: () => Promise.resolve(true),
      refresh: () => Promise.resolve(),
      leave: () => this.leave(),
    };
  }

  /** Whether the writer's last write holds all of this page's own typing. */
  private covered(): boolean {
    const doc = this.doc;
    if (doc === null) return true;
    const own = Y.decodeStateVector(Y.encodeStateVector(doc)).get(doc.clientID) ?? 0;
    if (own === 0) return true;
    if (this.written === null) return false;
    return (Y.decodeStateVector(this.written.sv).get(doc.clientID) ?? 0) >= own;
  }

  // Ending.

  /**
   * Ends the session: back to the normal save and merge (R-3.6.177). Closing (the editor goes),
   * what the session holds is written, and the writer tells the others what its last write
   * holds; resolves to the text and its base when that write failed, to be kept (null: nothing
   * left unsaved).
   */
  private async end(closing: boolean): Promise<Unsaved | null> {
    const note = this.opts.note;
    const role = this.role;
    const text = this.text?.toJSON() ?? this.current();
    const covered = this.covered();
    const doc = this.doc;
    const sv = doc === null ? null : Y.encodeStateVector(doc);
    // Its last writes are the session's too (R-3.6.177).
    const credit = this.credit();
    this.role = "off";
    note.setLive(null);
    let unsaved: Unsaved | null = null;
    if (role === "writer" && text !== null && this.baseHash !== null) {
      const expected = this.baseHash;
      const typed = !this.since.empty || text !== this.base;
      this.unbind();
      note.hash = expected;
      // What was typed since the last write: a normal save against that write, merged by the core.
      if (typed && !closing) {
        await note.save(credit);
      } else if (typed) {
        const fresh = await note.writeLive(text, expected, credit);
        if (fresh === null) unsaved = { text, expected };
        // The others hear what it holds, so whoever writes next merges from it (R-3.6.177).
        else if (sv !== null) this.send(WRITTEN, utf8.encode(JSON.stringify({ hash: fresh.hash, sv: toBase64(sv) })));
      }
    } else if (role === "follower" && text !== null) {
      this.unbind();
      if (covered) {
        // Everything typed here is in the writer's writes: the note is the file's again.
        note.markSaved();
        if (!closing) await note.reload();
      } else {
        // Typing the writer never wrote (the connection was lost): a normal change, merged onto
        // the file from the writer's last write this page heard of (R-3.6.177).
        const bases = [this.written?.hash, this.joinHash].filter((h): h is ContentHash => h !== null && h !== undefined);
        let saved = false;
        for (const base of bases) {
          if (await note.writeText(text, base, credit)) {
            saved = true;
            break;
          }
        }
        const expected = bases[0] ?? note.hash;
        if (!saved && closing && expected !== null) unsaved = { text, expected };
      }
    } else {
      this.unbind();
    }
    this.written = null;
    this.tell();
    return unsaved;
  }

  /**
   * The editor closes (its note's last): the session ends with what it holds written; resolves
   * to what couldn't be written, for the note to keep (E13). The link goes once that is done.
   */
  leave(): Promise<Unsaved | null> {
    this.ended = true;
    this.stopMembers();
    const link = this.link;
    const final = this.queue(() => this.end(true));
    const release = () => {
      this.leaving = null;
      if (this.link === link) this.link = null;
      link?.release();
    };
    this.leaving = final.then(release, release);
    return final;
  }

  /** The editor closed while the session was off: nothing to write, only the hub to tell. */
  dispose(): void {
    if (this.ended) return;
    this.ended = true;
    this.stopMembers();
    this.link?.release();
    this.link = null;
    if (this.role !== "off") void this.queue(() => this.end(true));
  }
}
