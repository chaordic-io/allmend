// SPDX-License-Identifier: AGPL-3.0-or-later
// The rows of the "Link to…" picker (R-3.6.98; docs/proposals/friendlier-linking.md §3.4): what
// the typed text finds in the note's vault, in its groups, and what picking a row links to. The
// rows come from the core (the one field's ranked search, its projects, its headings); the link's
// text is the core's too (`linkFor`): the UI never writes `[[…]]` itself.
import type { CoreApi } from "../../core/api";
import { CoreError } from "../../core/errors";
import type { LinkTo, NotePath, TaskRef, TaskStatus, VaultId } from "../../core/types";
import { isWebAddress } from "../../platform/webAddress";
import { foldText, matchesWords } from "../commands";
import { ensureTaskId } from "./insertFor";
import { parentOf } from "../notes/tree";

/** How many notes the picker lists, and projects. */
export const PICKER_NOTES = 8;
/** How many tasks it lists: open ones first, then done and cancelled. */
export const PICKER_TASKS = 5;

/** One row of the picker, in the order the rows are shown. */
export type PickerRow =
  | { readonly kind: "note"; readonly path: NotePath; readonly title: string }
  /** A project, linked by its index note. */
  | { readonly kind: "project"; readonly path: NotePath; readonly title: string }
  | { readonly kind: "heading"; readonly path: NotePath; readonly heading: string }
  | { readonly kind: "task"; readonly task: TaskRef; readonly title: string; readonly status: TaskStatus }
  /** "Create note “…”": the note is made in the folder of the note being edited, then linked. */
  | { readonly kind: "create"; readonly title: string }
  /** "Link to <address>". */
  | { readonly kind: "web"; readonly address: string };

/** What can't be in a note's name for a link to name it (R-3.10.38): no "Create note" for it. */
const UNLINKABLE = /[#|[\]\n\r]/u;

/** The text as typed, split at its first `#`: the note part and the heading part (none without a `#`). */
export function splitHeading(text: string): { readonly note: string; readonly heading: string | null } {
  const at = text.indexOf("#");
  return at === -1 ? { note: text.trim(), heading: null } : { note: text.slice(0, at).trim(), heading: text.slice(at + 1).trim() };
}

/**
 * The picker's rows for `query` in `vault`: a web address only links to it; otherwise the notes
 * the one search field finds for it (by title and path, R-3.6.54), the projects whose title has
 * its words, the headings when it has a `#` (`Note#Head`), the tasks it finds (open first), and
 * "Create note" last when no note is called exactly that.
 */
export async function loadPickerRows(core: CoreApi, vault: VaultId, query: string, locale: string): Promise<readonly PickerRow[]> {
  const text = query.trim();
  if (isWebAddress(text)) return [{ kind: "web", address: text }];
  const scope = { kind: "vault", vault } as const;
  const { note, heading } = splitHeading(text);
  const tasksWanted = heading === null && text !== "";
  const [notes, projects, open, closed, headings] = await Promise.all([
    note === ""
      ? core.listNotes(scope, PICKER_NOTES)
      : core.search(scope, { text: note, kind: "notes", titles: true, limit: PICKER_NOTES, locale }).then((r) => r.hits.filter((h) => h.kind === "note")),
    core.listProjects(scope),
    tasksWanted ? core.search(scope, { text, kind: "tasks", status: "open", limit: PICKER_TASKS, locale }).then((r) => r.hits) : Promise.resolve([]),
    tasksWanted ? core.search(scope, { text, kind: "tasks", status: "done", limit: PICKER_TASKS, locale }).then((r) => r.hits) : Promise.resolve([]),
    heading === null || heading === "" ? Promise.resolve([]) : core.suggest(scope, heading, ["headings"]),
  ]);
  const projectRows: PickerRow[] = projects
    .filter((p) => p.vault === vault && p.index !== null && matchesWords(p.title, note, locale))
    .sort((a, b) => a.title.localeCompare(b.title, locale))
    .slice(0, PICKER_NOTES)
    .map((p) => ({ kind: "project", path: p.index ?? p.path, title: p.title }));
  // A project's index note is listed as the project.
  const asProject = new Set(projectRows.map((p) => (p.kind === "project" ? p.path : "")));
  const noteRows: PickerRow[] = notes.filter((n) => !asProject.has(n.path)).map((n) => ({ kind: "note", path: n.path, title: n.title }));
  // Headings of the notes the note part found, or of any note when there is none.
  const found = new Set([...noteRows, ...projectRows].map((r) => (r.kind === "note" || r.kind === "project" ? r.path : "")));
  const headingRows: PickerRow[] = headings
    .filter((h) => h.kind === "headings" && (note === "" || found.has(h.path)))
    .slice(0, PICKER_NOTES)
    .map((h) => ({ kind: "heading", path: h.path, heading: h.label }));
  const taskRows: PickerRow[] = [...open, ...closed].flatMap((h): PickerRow[] =>
    h.task === null ? [] : [{ kind: "task", task: { vault: h.vault, path: h.path, line: h.line, id: h.task.id }, title: h.title, status: h.task.status }],
  );
  const rows: PickerRow[] = [...noteRows, ...projectRows, ...headingRows, ...taskRows.slice(0, PICKER_TASKS)];
  const named = (title: string) => foldText(title.normalize("NFC"), locale) === foldText(text.normalize("NFC"), locale);
  const exact = [...noteRows, ...projectRows].some((r) => (r.kind === "note" || r.kind === "project") && named(r.title));
  if (text !== "" && !exact && !UNLINKABLE.test(text)) rows.push({ kind: "create", title: text });
  return rows;
}

/**
 * What picking `row` links to: a task gets an `@id` first when it has none (`ensure_id`), a new
 * note is made in the folder of `from` (R-3.6.98, §Q9) and linked.
 */
export async function linkToOf(core: CoreApi, vault: VaultId, from: NotePath, row: PickerRow): Promise<LinkTo> {
  switch (row.kind) {
    case "note":
    case "project":
      return { kind: "note", path: row.path };
    case "heading":
      return { kind: "note", path: row.path, heading: row.heading };
    case "web":
      return { kind: "web", address: row.address };
    case "task":
      return { kind: "task", id: await ensureTaskId(core, row.task) };
    case "create": {
      const result = await core.applyOps(vault, [{ kind: "create_note", folder: parentOf(from), name: row.title }]);
      if (result.created === null) throw new CoreError("internal", "the note was not made");
      return { kind: "note", path: result.created };
    }
  }
}

/** The link the core writes for a picked row, with `text` (none in a table cell). */
export async function writeLink(core: CoreApi, vault: VaultId, from: NotePath, row: PickerRow, text: string | null, inTableCell: boolean): Promise<string> {
  return core.linkFor(vault, from, await linkToOf(core, vault, from, row), text, inTableCell);
}

/** The link's text the selection gives: none for an empty or blank one. */
export function linkText(selected: string): string | null {
  return selected.trim() === "" ? null : selected;
}

/**
 * Whether `text` can be a link's text, as the core judges it (R-3.10.38: `invalid` with field
 * `text` for `[`, `]` or a line break): it is asked for a link from the note to itself.
 */
export async function textRefused(core: CoreApi, vault: VaultId, from: NotePath, text: string | null): Promise<boolean> {
  if (text === null) return false;
  try {
    await core.linkFor(vault, from, { kind: "note", path: from }, text, false);
    return false;
  } catch (raw: unknown) {
    if (raw instanceof CoreError && raw.code === "invalid" && raw.field === "text") return true;
    // Any other refusal is about the note, not the text: picking says it, if it comes to that.
    return false;
  }
}
