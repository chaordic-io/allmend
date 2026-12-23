// SPDX-License-Identifier: AGPL-3.0-or-later
// One document per note (R-3.6.109): the same note open in two panes is one document with one
// save path and one revision, so the two editors never save over each other. Each editor (a
// member) keeps its own CodeMirror view, cursor, undo history and widgets; what one types is
// forwarded to the others (CodeMirror's split-view pattern), and the document's version, its
// pending save and its re-reads after an outside change live here, once. The last editor to
// leave saves what isn't saved (E13); an editor opening the note meanwhile waits for that save,
// so it never reads the note from before it.
import { Annotation, Transaction, type ChangeSet } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import type { CoreApi } from "../../core/api";
import { CoreError, toCoreError } from "../../core/errors";
import type {
  ContentHash,
  NoteDocument,
  NotePath,
  VaultId,
} from "../../core/types";
import { registerEditor, trackLeaving } from "./openEditor";
import { keepUnsaved, takeUnsaved, type Unsaved } from "./unsaved";

/** Marks changes that came from the core, so they aren't saved back. */
export const fromCore = Annotation.define<boolean>();
/** Marks a change typed in another editor of the same note and forwarded: saved by that editor's save, once. */
export const fromTwin = Annotation.define<boolean>();

/** How long the editor waits after typing before it saves. */
export const SAVE_DELAY_MS = 800;

/** `text` as CodeMirror holds it: every line break (CRLF, CR or LF) as LF. */
export function asEditorText(text: string): string {
  return text.replace(/\r\n?/g, "\n");
}

/**
 * What a live session's write names beside its writer (R-3.6.177, §Q16 (a)): the session, the same
 * in all its writes, and everyone else whose typing went into it (`user:<id>`), so the Changes feed
 * names them and undoes the session as a whole.
 */
export interface LiveCredit {
  readonly session: string;
  readonly coauthors: readonly string[];
}

/**
 * A live session's say in the note while it runs (./liveSession.ts, R-3.6.177): its writer writes
 * the session's text and takes in outside changes; a follower writes nothing until it ends.
 */
export interface LiveHooks {
  /** The longest typing waits before it is saved (null: the normal pause only). */
  readonly maxWaitMs: number | null;
  /** Something changed the editor's text that was not the core (typing, or the session). */
  typed(changes: ChangeSet): void;
  /** Instead of the normal save. */
  save(): Promise<boolean>;
  /** Instead of the normal re-read after an outside change. */
  refresh(): Promise<void>;
  /**
   * The note's last editor closes: the session ends, writing what it holds; resolves to the text
   * that couldn't be written and the version it was edited from (null: all written).
   */
  leave(): Promise<Unsaved | null>;
}

/** One editor of the note. */
export interface Member {
  /** Its view, once made. */
  readonly view: () => EditorView | null;
  /** Brings its view to the core's version of the note (its own dispatch, keeping its cursor). */
  readonly apply: (next: NoteDocument) => void;
  /** A save failed (the error) or succeeded again (null). */
  readonly saveError: (error: CoreError | null) => void;
}

export class SharedNote {
  /** The core's latest version of the note, once read. */
  doc: NoteDocument | null = null;
  /** The version the text in the editors was edited from: what a save expects. */
  hash: ContentHash | null = null;
  /** Counts local edits, so a save's re-read doesn't overwrite edits made while it ran. */
  edits = 0;
  /** `edits` as of the last save that reached the core: fewer means unsaved text (E13). */
  savedEdits = 0;
  /** The last failed save's error. */
  lastSaveError: CoreError | null = null;
  /** The first read of the note, after any save of an earlier editor that was still running. */
  readonly loaded: Promise<NoteDocument>;
  private saveTimer: number | null = null;
  private readonly members = new Set<Member>();
  /** Whether an editor has taken the text left unsaved (`takeUnsaved`). */
  private unsavedTaken = false;
  /** The text of the last editor to close while another was still opening, until that one has a view. */
  private stash: string | null = null;
  private readonly stop: (() => void)[] = [];
  /** The live session's hooks while one runs (R-3.6.177). */
  private live: LiveHooks | null = null;
  /** When the pending save was first asked for, for a live session's longest wait. */
  private saveAsked: number | null = null;
  /** Hear when an editor of the note opens or closes. */
  private readonly memberListeners = new Set<() => void>();

  private readonly core: CoreApi;
  readonly vault: VaultId;
  readonly path: NotePath;

  constructor(
    core: CoreApi,
    vault: VaultId,
    path: NotePath,
    after: Promise<void>,
  ) {
    this.core = core;
    this.vault = vault;
    this.path = path;
    this.loaded = after
      .then(() => core.readNote(vault, path))
      .then((note) => {
        this.doc = note;
        this.hash = note.hash;
        return note;
      });
    // The notes tree saves this note's unsaved text before it renames, moves or deletes it (E13).
    this.stop.push(
      registerEditor(vault, path, async () => {
        if (!this.dirty() || (await this.save())) return null;
        return this.lastSaveError ?? new CoreError("io");
      }),
    );
    // A change from elsewhere (an agent, another app): save pending edits first, then merge.
    this.stop.push(
      core.subscribe((event) => {
        // Every vault has an `Inbox.md`: only this vault's change to this note counts.
        if (
          event.kind !== "vaultChanged" ||
          event.vault !== vault ||
          !event.paths.includes(path)
        )
          return;
        this.refresh().catch((raw: unknown) => {
          this.broadcastError(toCoreError(raw));
        });
      }),
    );
  }

  /** Whether some text isn't saved yet: a save pending, or one that failed. */
  dirty(): boolean {
    return this.saveTimer !== null || this.edits !== this.savedEdits;
  }

  /** The text the editors hold (they hold the same), or null before any has a view. */
  text(): string | null {
    for (const member of this.members) {
      const view = member.view();
      if (view !== null) return view.state.doc.toString();
    }
    return this.stash;
  }

  /**
   * The text left unsaved when the note was last left, given once, to the first editor that
   * made its view: it comes back as an edit, saved against the version it was made from
   * (R-3.10.6, E13). It stays kept (./unsaved.ts) until an editor takes it here, so an editor
   * that goes before its view is made never drops it.
   */
  takeUnsaved(): Unsaved | undefined {
    if (this.unsavedTaken) return undefined;
    this.unsavedTaken = true;
    const unsaved = takeUnsaved(this.vault, this.path);
    if (unsaved !== undefined) this.hash = unsaved.expected;
    return unsaved;
  }

  join(member: Member): void {
    this.members.add(member);
    this.membersChanged();
  }

  /** Hears when an editor of the note opens or closes (a live session runs in a note's only one, R-3.6.176). */
  onMembers(listener: () => void): () => void {
    this.memberListeners.add(listener);
    return () => {
      this.memberListeners.delete(listener);
    };
  }

  private membersChanged(): void {
    for (const listener of [...this.memberListeners]) listener();
  }

  /** Whether one editor shows the note (a live session needs that, R-3.6.176). */
  single(): boolean {
    return this.members.size === 1;
  }

  /** A live session takes over saving and re-reading (null: the normal ways again). */
  setLive(hooks: LiveHooks | null): void {
    this.live = hooks;
  }

  /** An editor made its view: from now on the views hold the text. */
  viewMade(): void {
    this.stash = null;
  }

  /** Brings every editor to the core's version of the note. */
  applyDocument(next: NoteDocument): void {
    this.doc = next;
    this.hash = next.hash;
    for (const member of this.members) member.apply(next);
  }

  /** `applyDocument`, unless someone typed since `editsBefore` or text is unsaved: then the
   * editors keep their text, and the pending save merges it with the core's version (E13). */
  applyIfUntouched(next: NoteDocument, editsBefore: number): void {
    if (this.edits === editsBefore && !this.dirty()) this.applyDocument(next);
  }

  /** Saves the editors' text (a live session's last typing names it, `credit`); resolves to whether it reached the core. */
  async save(credit?: LiveCredit): Promise<boolean> {
    if (this.saveTimer !== null) window.clearTimeout(this.saveTimer);
    this.saveTimer = null;
    this.saveAsked = null;
    if (this.live !== null) return this.live.save();
    const text = this.text();
    const expected = this.hash;
    if (text === null || expected === null) return false;
    return this.write(text, expected, credit);
  }

  private async write(text: string, expected: ContentHash, credit?: LiveCredit): Promise<boolean> {
    return (
      (await this.writeNote(text, expected, credit, (fresh, editsAtSave) => {
        // The core's parse of what was saved gives fresh spans.
        if (this.edits === editsAtSave) this.applyDocument(fresh);
        // Typed on meanwhile: the editors now hold `text` plus those keystrokes. Their base moves
        // to what was saved only when that is `text` itself. If the core merged in another
        // writer's change, the editors don't show it, so the base stays where it was and the next
        // save merges again, keeping that change (R-3.10.6, E13).
        else if (asEditorText(fresh.text) === text) this.hash = fresh.hash;
      })) !== null
    );
  }

  /**
   * Writes `text`, edited from `expected`, then reads the core's version after it and hands it to
   * `saved` with the edit count the write was asked at; null when it failed: the error shown, the
   * text still in the editors, and the next edit, leaving the note or an outside change tries
   * again (never lose an edit, E13).
   */
  private async writeNote(
    text: string,
    expected: ContentHash,
    credit: LiveCredit | undefined,
    saved: (fresh: NoteDocument, editsAtSave: number) => void,
  ): Promise<NoteDocument | null> {
    const editsAtSave = this.edits;
    const write = { vault: this.vault, path: this.path, expected, text };
    try {
      await this.core.applyOps(this.vault, [
        // A live session's write names the session and its co-authors (R-3.6.177).
        credit === undefined
          ? { kind: "write_note", ...write }
          : { kind: "write_live_note", ...write, session: credit.session, coauthors: credit.coauthors },
      ]);
      this.savedEdits = Math.max(this.savedEdits, editsAtSave);
      this.broadcastError(null);
      const fresh = await this.core.readNote(this.vault, this.path);
      saved(fresh, editsAtSave);
      return fresh;
    } catch (raw: unknown) {
      const error = toCoreError(raw);
      this.lastSaveError = error;
      this.broadcastError(error);
      return null;
    }
  }

  /**
   * A local edit happened (`edit`, else only a save is wanted): the save waits for the typing's
   * pause, in a live session at most its longest wait.
   */
  scheduleSave(edit = true): void {
    if (edit) this.edits += 1;
    const now = Date.now();
    this.saveAsked ??= now;
    const longest = this.live?.maxWaitMs ?? null;
    if (
      this.saveTimer !== null &&
      longest !== null &&
      now - this.saveAsked >= longest
    )
      return;
    if (this.saveTimer !== null) window.clearTimeout(this.saveTimer);
    const wait =
      longest === null
        ? SAVE_DELAY_MS
        : Math.min(SAVE_DELAY_MS, Math.max(0, this.saveAsked + longest - now));
    this.saveTimer = window.setTimeout(() => void this.save(), wait);
  }

  /**
   * Writes `text`, edited from `expected`, for a live session (the core merges another writer's
   * change in, R-3.10.6): the core's version after it, or null when it failed (its error shown,
   * the text still in the editor). `credit` names the session and its co-authors (R-3.6.177).
   */
  writeLive(text: string, expected: ContentHash, credit?: LiveCredit): Promise<NoteDocument | null> {
    return this.writeNote(text, expected, credit, (fresh) => {
      this.doc = fresh;
      this.hash = fresh.hash;
    });
  }

  /** Writes `text` edited from `expected` the normal way (a live session's end, naming it: `credit`); whether it reached the core. */
  writeText(text: string, expected: ContentHash, credit?: LiveCredit): Promise<boolean> {
    return this.write(text, expected, credit);
  }

  /** The core's version of the note now, read without showing it. */
  async reread(): Promise<NoteDocument> {
    const note = await this.core.readNote(this.vault, this.path);
    this.doc = note;
    return note;
  }

  /** Brings the editors to the core's version (a live session ended with nothing of its own unwritten). */
  async reload(): Promise<void> {
    this.applyDocument(await this.reread());
  }

  /** What the editors hold counts as saved (a live session's writer wrote it). */
  markSaved(): void {
    if (this.saveTimer !== null) window.clearTimeout(this.saveTimer);
    this.saveTimer = null;
    this.saveAsked = null;
    this.savedEdits = this.edits;
  }

  /**
   * What `from` typed (`changes`, not from the core): forwarded into every other editor, outside
   * their undo histories, and saved once.
   */
  typed(from: Member, changes: ChangeSet): void {
    for (const member of this.members) {
      if (member === from) continue;
      member
        .view()
        ?.dispatch({
          changes,
          annotations: [fromTwin.of(true), Transaction.addToHistory.of(false)],
        });
    }
    this.live?.typed(changes);
    this.scheduleSave();
  }

  private async refresh(): Promise<void> {
    // In a live session, the session takes the change in (R-3.6.177).
    if (this.live !== null) {
      await this.live.refresh();
      return;
    }
    // Unsaved text (pending, or left by a failed save) is saved first: the core merges it with
    // the outside change; re-reading instead would replace it (E13).
    if (this.dirty()) {
      await this.save();
      return;
    }
    const editsBefore = this.edits;
    // Typed on while the note was read: those keystrokes stay, and their save merges (E13).
    this.applyIfUntouched(
      await this.core.readNote(this.vault, this.path),
      editsBefore,
    );
  }

  private broadcastError(error: CoreError | null): void {
    for (const member of this.members) member.saveError(error);
  }

  /**
   * `member` leaves (its editor closes). With other editors still open nothing else happens.
   * The last one saves what isn't saved (also after a save that failed, E13); if that fails, the
   * text is kept for when the note is opened again (./unsaved.ts). Resolves to false only then.
   * The kept text is tried again before the window closes; `keptFailed` hears when that fails
   * (not when a change in the notes tree tries it: that change says why it can't go ahead).
   */
  leave(
    member: Member,
    keptFailed?: (error: CoreError) => void,
  ): Promise<boolean> | null {
    // Read while the leaving editor's view still holds it.
    const text = this.text();
    if (this.members.size > 1) {
      this.members.delete(member);
      // Another editor is still opening: it starts from this text.
      if (this.text() === null) this.stash = text;
      this.membersChanged();
      return null;
    }
    // A live session ends with the editor, writing what it holds (R-3.6.177); what it couldn't
    // write is kept, as below (E13).
    const live = this.live;
    if (live !== null) {
      this.members.delete(member);
      this.close();
      if (this.saveTimer !== null) window.clearTimeout(this.saveTimer);
      this.saveTimer = null;
      const final = live.leave().then((unsaved) => {
        if (unsaved !== null) this.keep(unsaved, keptFailed);
        return unsaved === null;
      });
      settling(this.core, this.vault, this.path, final);
      trackLeaving(final);
      return final;
    }
    const expected = this.hash;
    this.members.delete(member);
    this.close();
    if (text === null || expected === null || !this.dirty()) {
      if (this.saveTimer !== null) window.clearTimeout(this.saveTimer);
      return null;
    }
    if (this.saveTimer !== null) window.clearTimeout(this.saveTimer);
    this.saveTimer = null;
    const final = this.write(text, expected).then((saved) => {
      if (!saved) this.keep({ text, expected }, keptFailed);
      return saved;
    });
    settling(this.core, this.vault, this.path, final);
    trackLeaving(final);
    return final;
  }

  /** Keeps text that couldn't be saved as the last editor closed, for when the note opens again (./unsaved.ts). */
  private keep(unsaved: Unsaved, keptFailed?: (error: CoreError) => void): void {
    keepUnsaved(this.vault, this.path, unsaved, (kept, report) =>
      this.saveKept(kept, report ? keptFailed : undefined),
    );
  }

  /** Writes text kept after the editors closed (./unsaved.ts), against the version it was edited from. */
  private async saveKept(
    kept: Unsaved,
    failed?: (error: CoreError) => void,
  ): Promise<void> {
    try {
      await this.core.applyOps(this.vault, [
        {
          kind: "write_note",
          vault: this.vault,
          path: this.path,
          expected: kept.expected,
          text: kept.text,
        },
      ]);
    } catch (raw: unknown) {
      const error = toCoreError(raw);
      this.lastSaveError = error;
      failed?.(error);
      throw error;
    }
  }

  private close(): void {
    for (const stop of this.stop.splice(0)) stop();
    const open = notesOf(this.core);
    const key = keyOf(this.vault, this.path);
    if (open.get(key) === this) open.delete(key);
  }
}

const keyOf = (vault: VaultId, path: NotePath) => `${vault}\u0000${path}`;
/** The notes open in an editor, per core (each test has its own). */
const open = new WeakMap<CoreApi, Map<string, SharedNote>>();
/** The last editor's save of each note left, while it runs. */
const closing = new WeakMap<CoreApi, Map<string, Promise<unknown>>>();

function notesOf(core: CoreApi): Map<string, SharedNote> {
  let notes = open.get(core);
  if (notes === undefined) {
    notes = new Map();
    open.set(core, notes);
  }
  return notes;
}

function closingOf(core: CoreApi): Map<string, Promise<unknown>> {
  let saves = closing.get(core);
  if (saves === undefined) {
    saves = new Map();
    closing.set(core, saves);
  }
  return saves;
}

function settling(
  core: CoreApi,
  vault: VaultId,
  path: NotePath,
  save: Promise<unknown>,
): void {
  const saves = closingOf(core);
  const key = keyOf(vault, path);
  const done: Promise<unknown> = save.then(
    () => {
      if (saves.get(key) === done) saves.delete(key);
    },
    () => {
      if (saves.get(key) === done) saves.delete(key);
    },
  );
  saves.set(key, done);
}

/**
 * Joins `member` to the note's one document: the one already open, or a new one, read once any
 * earlier editor's last save has landed.
 */
export function acquireNote(
  core: CoreApi,
  vault: VaultId,
  path: NotePath,
  member: Member,
): SharedNote {
  const notes = notesOf(core);
  const key = keyOf(vault, path);
  let note = notes.get(key);
  if (note === undefined) {
    const earlier = closingOf(core).get(key);
    note = new SharedNote(
      core,
      vault,
      path,
      earlier === undefined ? Promise.resolve() : earlier.then(() => undefined),
    );
    notes.set(key, note);
  }
  note.join(member);
  return note;
}
