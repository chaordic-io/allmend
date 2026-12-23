// SPDX-License-Identifier: AGPL-3.0-or-later
// The notes tree (06 "Notes tree", docs/proposals/projects-tasks-notes-ux.md §3,
// docs/proposals/files-in-the-tree.md): the vault's folders, notes and other files from the core
// (`listFolders`), and every change to them as a core op through `applyOps` (or `addFile`), so
// the core writes the files and history (E12, R-3.3.11).
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { ApplyResult, FileKind, NotePath, Op, ProjectStatus, VaultScope, VaultSummary } from "../../core/types";
import { offerLink, useCopyLink } from "../links/copyLink";
import { useList, useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useAppState, useInVault, useScopedRevision } from "../AppState";
import { ERROR_MESSAGES, errorReason } from "../errors";
import { go } from "../go";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";
import { openEditorPaths, saveOpenEditor } from "../editor/openEditor";
import { unsavedPaths } from "../editor/unsaved";
import type { MenuItem } from "../Menu";
import { AnchoredMenu, anchorAt, anchorOf, type Anchor } from "../ui/AnchoredPopover";
import { AddButton } from "../AddButton";
import { DeleteDialog, MoveDialog, NameDialog } from "./NotesDialogs";
import { useOpenVaultFile } from "../attachments/Attachments";
import { addEach, prepareFiles, refusalOf } from "../attachments/attach";
import { formatSize, kindOf, MAX_ATTACHMENT_BYTES } from "../attachments/files";
import { canMove, fileStem, folderPaths, isWithin, joinPath, loadExpanded, parentOf, renameExpanded, saveExpanded, treeRows, withoutFolders, type TreeRow } from "./tree";
import { closedProjectFolders, useShowClosedProjects } from "./projectFilter";
import { ProjectStatusLabel, useProjectMenu } from "./ProjectStatus";
import { RowMenu } from "../tasks/RowMenu";
import { useBookmarkItems } from "./bookmarks";
import { FilterButton, FilterChip, focusTreeIn, typesIntoFilter, useTreeFilter, type TreeFilter } from "./TreeFilter";
import { isTemplatesFolder, NewNoteFromTemplate, useAddStarterTemplates, useSetDailyTemplate, useTemplatePaths } from "./templates";
import { onRevealInTree } from "./reveal";
import { useProcedureItems } from "./procedures";
import { useLayoutActions, wantsNewTab } from "../layout/useLayout";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import type { Route } from "../../routing/routes";
import { indentOf, rowTooltip, splitName } from "./treeName";
import { LiveMark, useLivePresence } from "../editor/LiveHere";

/** What a row's menu, or a dialog, acts on: a row, or a folder to make something in. */
interface Target {
  readonly kind: "folder" | "note" | "file";
  readonly path: string;
  readonly name: string;
}
type Dialogs =
  | { readonly kind: "newNote" | "newFolder" | "newFromTemplate"; readonly folder: string }
  | { readonly kind: "rename" | "move" | "delete"; readonly target: Target };
interface Menu {
  /** The row the menu is for; null for the tree's own "+" (new things at the top). */
  readonly target: Target | null;
  readonly folder: string;
  /** Where it hangs from: the pointer's point for a right-click (R-3.6.157), else below the row or the "+". */
  readonly anchor: Anchor;
}

/** The MIME type a dragged row (a note, file or folder) carries (06: drag a row onto a folder to move it). */
const NOTE_DRAG = "application/x-vault-note";

/** Whether a drag carries files from the file manager (R-3.6.64), not a row of the tree. */
const carriesFiles = (event: React.DragEvent) => Array.from(event.dataTransfer.types).includes("Files");


/** Whether `op` renames, moves or deletes the note or file at `path` (itself, or a folder it is in). */
function touches(op: Op, path: string): boolean {
  if (op.kind === "rename_note" || op.kind === "rename_note_as" || op.kind === "move_note" || op.kind === "delete_note") return op.path === path;
  if (op.kind === "rename_file" || op.kind === "move_file" || op.kind === "delete_file") return op.path === path;
  if (op.kind === "rename_folder" || op.kind === "rename_folder_as") return op.from !== "" && isWithin(path, op.from);
  if (op.kind === "delete_folder") return op.path !== "" && isWithin(path, op.path);
  return false;
}

/** Where the note at `path`, which `op` touches, is after `op`: its new path, or null when deleted. */
function pathAfter(op: Op, path: string, result: ApplyResult): string | null {
  const inFolder = (from: string, to: string) => `${to}${path.slice(from.length)}`;
  if (op.kind === "rename_note") return op.to;
  if (op.kind === "rename_note_as" || op.kind === "rename_file") return result.created ?? path;
  if (op.kind === "move_note" || op.kind === "move_file") return joinPath(op.folder, path.slice(path.lastIndexOf("/") + 1));
  if (op.kind === "rename_folder") return inFolder(op.from, op.to);
  if (op.kind === "rename_folder_as") return result.created === null ? path : inFolder(op.from, result.created);
  return null;
}

/** Where the note now at `path` was before `op`, when `op` put it there (Undo takes it back); else null.
 * A folder op moved only the files it wrote (`result.files`, each at its new path): a note made in
 * the folder since stays where it is when the move is undone, and so does the editor (E13). */
function pathBefore(op: Op, path: string, result: ApplyResult): string | null {
  const inFolder = (from: string, to: string) => (isWithin(path, from) && result.files.some((f) => f.path === path) ? `${to}${path.slice(from.length)}` : null);
  if (op.kind === "move_note" || op.kind === "move_file") return path === joinPath(op.folder, op.path.slice(op.path.lastIndexOf("/") + 1)) ? op.path : null;
  if (op.kind === "rename_note") return path === op.to ? op.path : null;
  if (op.kind === "rename_note_as" || op.kind === "rename_file") return result.created !== null && path === result.created ? op.path : null;
  if (op.kind === "rename_folder") return inFolder(op.to, op.from);
  if (op.kind === "rename_folder_as") return result.created === null ? null : inFolder(result.created, op.from);
  return null;
}

function Chevron({ open, onToggle }: { readonly open: boolean; readonly onToggle: () => void }) {
  // A pointer target only: the keys open and close a folder with the arrows (06 "Notes tree").
  return (
    <span
      className="tree__toggle"
      onClick={(event) => {
        event.stopPropagation();
        onToggle();
      }}
    >
      <svg className={`tree__chevron${open ? " tree__chevron--open" : ""}`} viewBox="0 0 24 24" aria-hidden="true">
        <path d="M9 6l6 6-6 6" />
      </svg>
    </span>
  );
}

/** A project folder's mark (R-3.6.41): opens the project's page. */
function ProjectMark({ name, href, onNavigate }: { readonly name: string; readonly href: string; readonly onNavigate?: (() => void) | undefined }) {
  const t = useT();
  return (
    <button
      type="button"
      className="tree__project"
      tabIndex={-1}
      aria-label={t("notes.openProject", { name })}
      title={t("notes.openProject", { name })}
      onClick={(event) => {
        event.stopPropagation();
        go(href);
        onNavigate?.();
      }}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M4 7h16v12H4zM9 7V5h6v2" />
      </svg>
    </button>
  );
}

/** Each row's icon: a folder, a note, and a file by its kind (R-3.6.62). */
const ICONS: Readonly<Record<"folder" | "note" | FileKind, string>> = {
  folder: "M4 7h6l2 2h8v10H4z",
  note: "M6 3h9l4 4v14H6z",
  pdf: "M6 3h9l4 4v14H6zM9 13h6M9 16h4",
  image: "M4 5h16v14H4zM4 16l5-5 4 4 2-2 5 5M15 9h.01",
  other: "M6 3h9l4 4v14H6zM15 3v4h4",
};

function RowIcon({ kind }: { readonly kind: "folder" | "note" | FileKind }) {
  return (
    <svg className={`tree__icon tree__icon--${kind}`} viewBox="0 0 24 24" aria-hidden="true">
      <path d={ICONS[kind]} />
    </svg>
  );
}

/** A row's name, shortened in its middle when it doesn't fit, its whole name and path as its tooltip (R-3.6.152). */
function RowName({ name, path }: { readonly name: string; readonly path: string }) {
  const { head, space, tail } = splitName(name);
  // The parts are drawn side by side, apart (flex items, which an accessible name separates with a
  // space), so the row is named by the whole name, written once, out of sight; the drawing is
  // hidden from assistive technology. The tail's margin draws a space at the seam.
  return (
    <>
      <span className="tree__label" title={rowTooltip(name, path)} aria-hidden="true">
        <span className="tree__name-head">{head}</span>
        {tail !== "" && <span className={space === "" ? "tree__name-tail" : "tree__name-tail tree__name-tail--spaced"}>{tail}</span>}
      </span>
      <span className="tree__name visually-hidden">{name}</span>
    </>
  );
}

export function NotesTree({
  vault,
  root = "",
  label,
  heading,
  filter: shared,
  current,
  onNavigate,
  followFilter = false,
  revealable = false,
}: {
  readonly vault: VaultSummary;
  /** The sidebar's tree: the folder of a done or archived project is left out, or shown dimmed and
   * labelled, as the Notes menu's "Show done and archived projects" says (R-3.6.60). */
  readonly followFilter?: boolean;
  /** The sidebar's tree, which answers "Show in notes tree" (R-3.6.148, R-3.6.149); a project
   * page's tree of its folder does not. */
  readonly revealable?: boolean;
  /** The heading the "+" sits beside (the sidebar's Notes tab: "Notes", or the vault's name). */
  readonly heading?: string;
  /** The Notes tab's one filter, over every tree and "Recent" (its chip is above them all);
   * without it the tree has its own, its chip in the tree's bar. */
  readonly filter?: TreeFilter;
  /** The folder the tree starts at: the vault's root, or a project's folder (its Notes tab). */
  readonly root?: string;
  readonly label: string;
  /** The note open in the editor, marked in the tree. */
  readonly current?: string | undefined;
  /** After a note is opened (the phone drawer closes). */
  readonly onNavigate?: () => void;
}) {
  const t = useT();
  const copyLink = useCopyLink();
  // "Bookmark" / "Remove bookmark" on a note's or a file's row (R-3.6.105).
  const bookmarkItem = useBookmarkItems(useAppState(), vault.id);
  const intl = useIntl();
  const core = useCore();
  const toast = useToast();
  const inVault = useInVault();
  const { bump, vault: firstVault } = useAppState();
  const layout = useLayoutActions();
  const keyboard = useKeyboardPlatform();
  const id = useId();
  const storageId = `${vault.id}|${root}`;
  // This vault's own: a change in another vault reloads no tree but its own (R-3.6.154).
  const vaultScope = useMemo((): VaultScope => ({ kind: "vault", vault: vault.id }), [vault.id]);
  const filesRev = useScopedRevision(vaultScope, "files", "projects");
  const folders = useLoad(() => core.listFolders(vault.id, root === "" ? undefined : (root as NotePath)), [core, vault.id, root, filesRev]);
  const [expanded, setExpanded] = useState<Set<string>>(() => loadExpanded(storageId));
  const ownFilter = useTreeFilter();
  const filtering = shared ?? ownFilter;
  const filter = filtering.text;
  const container = useRef<HTMLDivElement>(null);
  // Project folders carry a mark that opens the project (R-3.6.41), matched by folder.
  const projectsRev = useScopedRevision(vaultScope, "projects");
  const projects = useLoad(() => core.listProjects(vaultScope), [core, vaultScope, projectsRev]);
  const projectAt = useMemo(() => new Map((projects.status === "ready" ? projects.value : []).map((p) => [p.folder, p])), [projects]);
  // R-3.6.60: the closed projects' folders of this vault (by shown status), and whether the
  // sidebar's tree shows them (off by default, remembered on the device).
  const [showClosed, setShowClosed] = useShowClosedProjects();
  const closed = useMemo(() => {
    if (!followFilter || projects.status !== "ready") return new Map<string, ProjectStatus>();
    const prefix = `${vault.id}|`;
    return new Map([...closedProjectFolders(projects.value)].filter(([k]) => k.startsWith(prefix)).map(([k, status]) => [k.slice(prefix.length), status] as const));
  }, [followFilter, projects, vault.id]);
  const hidden = useMemo(() => (showClosed ? new Set<string>() : new Set(closed.keys())), [showClosed, closed]);
  /** A row in a closed project's folder, shown dimmed (R-3.6.60). */
  const dimmed = (path: string) => [...closed.keys()].some((folder) => isWithin(path, folder));
  // R-3.6.61: a project folder's menu offers its status actions.
  const projectMenu = useProjectMenu();
  const projectHref = (folder: string) => {
    const project = projectAt.get(folder);
    return project === undefined ? null : formatHash({ section: "projects", key: project.key, ...inVault(vault.id) });
  };
  const openElsewhere = useLivePresence(vault.id);
  const [focused, setFocused] = useState<string | null>(null);
  const [menu, setMenu] = useState<Menu | null>(null);
  const [dialog, setDialog] = useState<Dialogs | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [dragged, setDragged] = useState<string | null>(null);
  const items = useRef(new Map<string, HTMLLIElement>());
  // "Add file…" (R-3.6.64): the picker (found by its id when a menu line is chosen), and the
  // folder it adds to.
  const pickerId = `${id}-files`;
  const [pickFolder, setPickFolder] = useState<string | null>(null);
  const openFile = useOpenVaultFile();
  // Templates (R-3.6.104): a template's row offers "Use as daily template".
  const templates = useTemplatePaths(vault.id);
  const setDailyTemplate = useSetDailyTemplate();
  const addStarters = useAddStarterTemplates();
  // Procedures (R-3.6.117): a note's row offers "Mark as procedure", a procedure's "Start procedure…" and "Unmark as procedure".
  const procedureItems = useProcedureItems(vault.id);

  const entries = useMemo(() => (folders.status === "ready" ? folders.value : []), [folders]);
  const shownEntries = useMemo(() => withoutFolders(entries, hidden, root), [entries, hidden, root]);
  const rows = useMemo(() => treeRows(shownEntries, root, expanded, filter, intl.locale), [shownEntries, root, expanded, filter, intl.locale]);
  const active = rows.find((r) => r.path === focused) ?? rows[0];

  const changeExpanded = (next: Set<string>) => {
    setExpanded(next);
    saveExpanded(storageId, next);
  };
  const toggle = (path: string, open?: boolean) => {
    const next = new Set(expanded);
    if (open ?? !next.has(path)) next.add(path);
    else next.delete(path);
    changeExpanded(next);
  };


  const focusRow = (path: string) => {
    setFocused(path);
    items.current.get(path)?.focus();
  };

  // "Show in notes tree" (R-3.6.148): the folders the note is in open, and its row gets the focus
  // once it is drawn; for the tree itself (the vault menu's choice of an open vault, R-3.6.149),
  // its first row. Only a tree of the request's vault that holds the note answers.
  const [revealing, setRevealing] = useState<{ readonly path: string | null } | null>(null);
  const latestExpanded = useRef(expanded);
  useEffect(() => {
    latestExpanded.current = expanded;
  });
  useEffect(
    () =>
      onRevealInTree((request) => {
        if (!revealable || request.vault !== vault.id || !isWithin(request.path, root)) return false;
        if (request.path === root) {
          setRevealing({ path: null });
          return true;
        }
        // A folder's index.md has no row of its own: its folder's row is the note's (R-3.6.41).
        const folder = parentOf(request.path);
        const target = folder !== root && request.path.slice(folder.length).toLowerCase() === "/index.md" ? folder : request.path;
        const next = new Set(latestExpanded.current);
        for (let above = parentOf(target); above !== root && above !== ""; above = parentOf(above)) next.add(above);
        setExpanded(next);
        saveExpanded(storageId, next);
        setFocused(target);
        setRevealing({ path: target });
        return true;
      }),
    [revealable, vault.id, root, storageId],
  );
  // The rows are drawn and the note isn't among them (a filter leaves it out, or it is gone): the
  // request ends here (adjusted while rendering), so no row drawn later takes the focus.
  if (revealing !== null && folders.status !== "loading") {
    const wanted = revealing.path ?? rows[0]?.path;
    if (wanted === undefined || !rows.some((r) => r.path === wanted)) setRevealing(null);
  }
  useEffect(() => {
    if (revealing === null) return;
    const path = revealing.path ?? rows[0]?.path;
    const row = path === undefined ? undefined : items.current.get(path);
    if (path === undefined || row === undefined) return;
    setRevealing(null);
    setFocused(path);
    row.scrollIntoView({ block: "nearest" });
    row.focus();
  }, [revealing, rows]);

  /** Opens `path` here, in a new tab or in the other pane (R-3.6.107). */
  const open = (path: string, where: "here" | "tab" | "beside" = "here") => {
    const route: Route = { section: "notes", path, ...inVault(vault.id) };
    if (where === "tab") layout.openTab(route);
    else if (where === "beside") layout.openBeside(route);
    else go(formatHash(route));
    onNavigate?.();
  };

  /** A click or Enter: a note opens; a PDF or an image opens as a page, any other file in the
   * system's app or as a download (R-3.6.62); a folder opens its `index.md`, or opens and closes
   * without one (R-3.6.41, assumed 2026-11-27). Mod+click or a middle click opens it in a new tab. */
  const activate = (row: TreeRow, where: "here" | "tab" = "here") => {
    if (row.kind === "note") open(row.path, where);
    else if (row.kind === "file") {
      if (row.fileKind === "other") openFile(vault.id, row.path);
      else open(row.path, where);
    } else if (row.index !== null) open(row.index, where);
    else toggle(row.path);
  };

  const list = useList();
  const reason = (error: unknown) => errorReason(t, list, toCoreError(error));

  /** Sends one op; a refusal is said in words. An op on the note open in the editor (or on a
   * folder it is in) saves the editor's unsaved text first, and then the editor follows the note
   * to its new path, or leaves it when it is deleted, so no save writes the old path again (E13). */
  const write = async (op: Op, name: string): Promise<ApplyResult | null> => {
    const opened = current !== undefined && touches(op, current) ? current : null;
    // Every editor of a note the op touches saves first: the active one and the other pane's, and
    // the text a closed editor of one could not save (./editor/unsaved.ts).
    const touched = [...openEditorPaths(vault.id), ...unsavedPaths(vault.id)].filter((p) => touches(op, p));
    for (const path of new Set([...(opened === null ? [] : [opened]), ...touched])) {
      const unsaved = await saveOpenEditor(vault.id, path);
      if (unsaved !== null) {
        toast({ text: t("notes.failed", { name, reason: reason(unsaved) }) });
        return null;
      }
    }
    let result: ApplyResult;
    try {
      result = await core.applyOps(vault.id, [op]);
      bump();
    } catch (error) {
      toast({ text: t("notes.failed", { name, reason: reason(error) }) });
      return null;
    }
    // Every tab showing a note the op moved follows it; one whose note was deleted shows the
    // Notes place, as the active one does (R-3.6.107).
    layout.retarget((route) => {
      if (route.section !== "notes" || route.path === undefined || (route.vault ?? firstVault?.id) !== vault.id || !touches(op, route.path)) return route;
      const next = pathAfter(op, route.path, result);
      return next === null ? { section: "notes", ...inVault(vault.id) } : { ...route, path: next };
    });
    if (opened !== null) {
      const next = pathAfter(op, opened, result);
      go(formatHash(next === null ? { section: "notes", ...inVault(vault.id) } : { section: "notes", path: next, ...inVault(vault.id) }));
    }
    return result;
  };

  /** Undo of a change that made several (a folder's files): every one, newest first (R-3.3.11).
   * When the change put the open note where it is, its unsaved text is saved first and the editor
   * follows it back, so no save writes the path the Undo took it from (E13). */
  const undoAll = (op: Op, result: ApplyResult, name: string) => () => {
    void (async () => {
      // What is open when Undo is clicked, which may be long after the change.
      const opened = openEditorPaths(vault.id).find((path) => pathBefore(op, path, result) !== null);
      const back = opened === undefined ? null : pathBefore(op, opened, result);
      if (opened !== undefined) {
        const unsaved = await saveOpenEditor(vault.id, opened);
        if (unsaved !== null) {
          toast({ text: t("notes.failed", { name, reason: reason(unsaved) }) });
          return;
        }
      }
      try {
        for (const change of [...result.changes].reverse()) await core.undo(vault.id, change);
      } catch (error) {
        toast({ text: t("notes.failed", { name, reason: reason(error) }) });
        bump();
        return;
      }
      bump();
      if (back !== null) go(formatHash({ section: "notes", path: back, ...inVault(vault.id) }));
    })();
  };

  const folderLabel = (path: string) => (path === root ? t("notes.topLevel") : (entries.find((e) => e.path === path)?.name ?? fileStem(path)));

  const move = async (target: Target, folder: string) => {
    if (!canMove(target.kind, target.path, folder)) return;
    const op: Op =
      target.kind === "note"
        ? { kind: "move_note", path: target.path as NotePath, folder }
        : target.kind === "file"
          ? { kind: "move_file", path: target.path as NotePath, folder }
          : { kind: "rename_folder", from: target.path, to: joinPath(folder, fileStem(target.path)) };
    const result = await write(op, target.name);
    if (result === null) return;
    if (target.kind === "folder") changeExpanded(renameExpanded(expanded, target.path, joinPath(folder, fileStem(target.path))));
    toast({ text: t("notes.moved", { name: target.name, folder: folderLabel(folder) }), undo: undoAll(op, result, target.name) });
  };

  const save = async (name: string) => {
    if (dialog === null) return;
    setDialog(null);
    switch (dialog.kind) {
      case "newFromTemplate":
        return;
      case "newNote": {
        const result = await write({ kind: "create_note", folder: dialog.folder, name }, name);
        if (dialog.folder !== root) changeExpanded(new Set(expanded).add(dialog.folder));
        if (result !== null && result.created !== null) open(result.created);
        return;
      }
      case "newFolder": {
        const path = joinPath(dialog.folder, name);
        const result = await write({ kind: "create_folder", path }, name);
        if (result !== null) changeExpanded(new Set(expanded).add(path).add(dialog.folder));
        return;
      }
      case "rename": {
        const { target } = dialog;
        const parent = parentOf(target.path);
        // The core makes the typed name portable (R-3.6.42): a `/` renames, never moves.
        if (target.kind === "note") {
          await write({ kind: "rename_note_as", path: target.path as NotePath, name }, target.name);
        } else if (target.kind === "file") {
          // The core makes the name portable and rewrites every link to the file (R-3.10.25).
          await write({ kind: "rename_file", path: target.path as NotePath, name }, target.name);
        } else {
          const result = await write({ kind: "rename_folder_as", from: target.path, name }, target.name);
          if (result !== null) changeExpanded(renameExpanded(expanded, target.path, result.created ?? joinPath(parent, name)));
        }
        return;
      }
      case "move":
      case "delete":
        return;
    }
  };

  /** "New note from template…" (R-3.6.104): made as New note makes one, from the template. */
  const createFromTemplate = async (folder: string, name: string, template: NotePath) => {
    setDialog(null);
    const result = await write({ kind: "create_note", folder, name, template }, name);
    if (folder !== root) changeExpanded(new Set(expanded).add(folder));
    if (result !== null && result.created !== null) open(result.created);
  };

  const remove = async (target: Target) => {
    setDialog(null);
    const op: Op =
      target.kind === "note"
        ? { kind: "delete_note", path: target.path as NotePath }
        : target.kind === "file"
          ? { kind: "delete_file", path: target.path as NotePath }
          : { kind: "delete_folder", path: target.path };
    const result = await write(op, target.name);
    if (result !== null) toast({ text: t("notes.deleted", { name: target.name }), undo: undoAll(op, result, target.name) });
  };

  const targetOf = (row: TreeRow): Target => ({ kind: row.kind, path: row.path, name: row.name });

  /** Adds files to `folder`, each on its own (R-3.6.64): one over the limit is refused before the
   * core is called, a refusal is said in words, and the folder opens. One toast says it all, the
   * refusals first, since a toast replaces the one before it. */
  const addFiles = async (folder: string, files: readonly File[]) => {
    const limit = formatSize(intl, MAX_ATTACHMENT_BYTES);
    const { accepted, tooLarge } = prepareFiles(files, false, () => "");
    const said = tooLarge.map((file) => t("notes.addTooLarge", { name: file.name, limit }));
    const { added, failed } = await addEach(accepted, (name, bytes) => core.addFile(vault.id, folder, name, bytes));
    for (const { name, error } of failed) {
      const refusal = refusalOf(error, name);
      said.push(
        refusal === "tooLarge"
          ? t("notes.addTooLarge", { name, limit })
          : refusal === "isNote"
            ? t("notes.addIsNote", { name })
            : t("notes.addFailed", { name, reason: reason(error) }),
      );
    }
    if (added.length > 0) {
      bump();
      // From the folders open now, not when the add began: the user may have opened or closed
      // folders while the files were read and written.
      if (folder !== root)
        setExpanded((now) => {
          // Saving again is harmless should React call this twice.
          const next = new Set(now).add(folder);
          saveExpanded(storageId, next);
          return next;
        });
      const [only] = added;
      said.push(added.length === 1 && only !== undefined ? t("notes.addedOne", { name: only, folder: folderLabel(folder) }) : t("notes.addedMany", { count: added.length, folder: folderLabel(folder) }));
    }
    if (said.length > 0) toast({ text: said.join(" ") });
  };

  const pickFiles = (folder: string) => {
    setPickFolder(folder);
    document.getElementById(pickerId)?.click();
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (active === undefined || event.altKey || event.ctrlKey || event.metaKey) return;
    const at = rows.indexOf(active);
    const go = (row: TreeRow | undefined) => {
      if (row !== undefined) focusRow(row.path);
    };
    const handled = () => {
      event.preventDefault();
      event.stopPropagation();
    };
    // Typing filters the tree (R-3.6.41): the chip's field takes the key and what follows.
    if (!event.nativeEvent.isComposing && typesIntoFilter(event, filtering.on)) {
      handled();
      filtering.start(event.key);
      return;
    }
    switch (event.key) {
      case "Escape":
        if (!filtering.on) return;
        handled();
        filtering.end();
        return;
      case "ArrowDown":
        handled();
        go(rows[at + 1]);
        return;
      case "ArrowUp":
        handled();
        go(rows[at - 1]);
        return;
      case "Home":
        handled();
        go(rows[0]);
        return;
      case "End":
        handled();
        go(rows.at(-1));
        return;
      case "ArrowRight":
        handled();
        if (active.kind === "folder" && !active.expanded) toggle(active.path, true);
        else if (active.kind === "folder") go(rows[at + 1]?.parent === active.path ? rows[at + 1] : undefined);
        return;
      case "ArrowLeft":
        handled();
        if (active.kind === "folder" && active.expanded && filter === "") toggle(active.path, false);
        else if (active.parent !== null) go(rows.find((r) => r.path === active.parent));
        return;
      case "Enter":
        handled();
        activate(active);
        return;
      case "F2":
        handled();
        setDialog({ kind: "rename", target: targetOf(active) });
        return;
      case "Delete":
        handled();
        setDialog({ kind: "delete", target: targetOf(active) });
        return;
      case "ContextMenu":
      case "F10":
        if (event.key === "F10" && !event.shiftKey) return;
        handled();
        openMenu(targetOf(active), active.kind === "folder" ? active.path : (active.parent ?? root), anchorOf(items.current.get(active.path) ?? document.body));
        return;
    }
  };

  const openMenu = (target: Target | null, folder: string, anchor: Anchor) => {
    setMenu({ target, folder, anchor });
  };

  // What a drop a folder can't take does: nothing, and the drag says it can't drop there, rather
  // than falling through to the tree's top level (R-3.6.42).
  const noDropProps = {
    onDragOver: (event: React.DragEvent) => {
      event.preventDefault();
      event.stopPropagation();
      event.dataTransfer.dropEffect = "none";
      setDropTarget(null);
    },
    onDrop: (event: React.DragEvent) => {
      event.preventDefault();
      event.stopPropagation();
      setDropTarget(null);
      setDragged(null);
    },
  };

  // A row dragged onto a folder moves there; files dragged from the file manager are added to it
  // (R-3.6.42, R-3.6.62, R-3.6.64). A note or file row takes a drop for the folder it is shown in
  // (`row.parent ?? root`), as its indentation shows (review answer Q2,
  // docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md).
  const draggedRow = rows.find((r) => r.path === dragged);
  const dropProps = (folder: string) => ({
    onDragOver: (event: React.DragEvent) => {
      const fromOutside = draggedRow === undefined && carriesFiles(event);
      if (!fromOutside && draggedRow === undefined) return;
      // A row the folder can't take (a folder into itself or a folder in it, a row onto the folder
      // it is in) says so here, rather than passing the drag on to the tree's top level, which
      // showed it could drop there (R-3.6.42).
      if (draggedRow !== undefined && !canMove(draggedRow.kind, draggedRow.path, folder)) {
        noDropProps.onDragOver(event);
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      event.dataTransfer.dropEffect = fromOutside ? "copy" : "move";
      setDropTarget(folder);
    },
    onDragLeave: () => {
      setDropTarget((d) => (d === folder ? null : d));
    },
    onDrop: (event: React.DragEvent) => {
      event.preventDefault();
      event.stopPropagation();
      setDropTarget(null);
      setDragged(null);
      if (draggedRow !== undefined) {
        void move(targetOf(draggedRow), folder);
        return;
      }
      const files = Array.from(event.dataTransfer.files);
      if (files.length > 0) void addFiles(folder, files);
    },
  });

  const moveTargets = (target: Target): (readonly [string, string])[] =>
    folderPaths(entries)
      .filter((p) => isWithin(p, root) && canMove(target.kind, target.path, p))
      .map((p) => [p, p === root ? t("notes.topLevel") : p.slice(root === "" ? 0 : root.length + 1)] as const);

  // A tuple is a plain action; a project's own menu lines come as they are (one may be a line
  // that is not chosen, R-3.6.61).
  const menuItems = (m: Menu): (readonly [string, () => void] | MenuItem)[] => {
    const make: (readonly [string, () => void])[] = [
      [t("notes.newNote"), () => { setDialog({ kind: "newNote", folder: m.folder }); }],
      [t("template.newNote"), () => { setDialog({ kind: "newFromTemplate", folder: m.folder }); }],
      [t("notes.newFolder"), () => { setDialog({ kind: "newFolder", folder: m.folder }); }],
      [t("notes.addFile"), () => { pickFiles(m.folder); }],
    ];
    const target = m.target;
    if (target === null) return make;
    // A template note's row (R-3.6.104).
    const template = target.kind === "note" ? templates.get(target.path) : undefined;
    const project = target.kind === "folder" ? projectHref(target.path) : null;
    // Every folder is marked or unmarked as a project from here (R-3.6.43, R-3.10.22); the
    // tree's own top level has no row, so the vault's root offers neither.
    const marking: Op = { kind: project === null ? "mark_project" : "unmark_project", folder: target.path };
    const summary = target.kind === "folder" ? projectAt.get(target.path) : undefined;
    // A note, or a PDF or an image's page, opens in a new tab or the other pane (R-3.6.107).
    const opens = target.kind === "note" || (target.kind === "file" && kindOf(target.path) !== "other");
    const own: (readonly [string, () => void] | MenuItem)[] = [
      ...(project === null ? [] : ([[t("notes.openProjectItem"), () => { go(project); onNavigate?.(); }]] as const)),
      ...(summary === undefined ? [] : projectMenu.items(summary, projects.status === "ready" ? projects.value : [])),
      ...(target.kind === "folder"
        ? ([[t(project === null ? "notes.markProject" : "notes.unmarkProject"), () => void write(marking, target.name)]] as const)
        : []),
      // The templates folder's row (R-3.6.146).
      ...(target.kind === "folder" && isTemplatesFolder(vault, target.path) ? ([[t("template.addStarters"), () => { addStarters(vault); }]] as const) : []),
      [t("notes.rename"), () => { setDialog({ kind: "rename", target }); }],
      [t("notes.moveTo"), () => { setDialog({ kind: "move", target }); }],
      // "Copy link" (R-3.6.100): a note's link, to paste into another note or a task.
      ...(target.kind === "note" ? ([[t("link.copy"), () => { copyLink({ kind: "note", vault: vault.id, path: target.path as NotePath }); }]] as const) : []),
      ...(opens
        ? ([
            [t("tabs.openInNew"), () => { open(target.path, "tab"); }],
            [t("tabs.openBeside"), () => { open(target.path, "beside"); }],
          ] as const)
        : []),
      ...(target.kind === "folder" ? [] : [bookmarkItem({ kind: target.kind, path: target.path as NotePath })].filter((i): i is MenuItem => i !== null)),
      ...(template === undefined ? [] : ([[t("template.useDaily"), () => { setDailyTemplate(vault.id, template); }]] as const)),
      ...(target.kind === "note" ? procedureItems.items(target.path as NotePath, target.name) : []),
      [t("notes.delete"), () => { setDialog({ kind: "delete", target }); }],
    ];
    return target.kind === "folder" ? [...make, ...own] : own;
  };

  return (
    <div className="tree" ref={container} {...dropProps(root)}>
      <div className={heading === undefined ? "tree__bar" : "section-head"}>
        {heading !== undefined && <h2 className="section-head__title">{heading}</h2>}
        {shared === undefined && (
          <span className="tree__chip">
            <FilterChip
              filter={ownFilter}
              onLeave={(first) => {
                focusTreeIn(container.current, first);
              }}
            />
          </span>
        )}
        <span className="section-head__actions">
          <FilterButton filter={filtering} />
          {followFilter && heading !== undefined && (
            // The Notes header's "…" (R-3.6.60): what the tree shows.
            <RowMenu
              label={t("notes.options", { name: heading })}
              items={[
                {
                  key: "showClosed",
                  label: t("notes.showClosedProjects"),
                  toggle: true,
                  checked: showClosed,
                  onSelect: () => {
                    setShowClosed(!showClosed);
                  },
                },
              ]}
              tabbable
              className="section-head__menu"
              buttonClassName="add-button"
              title={t("notes.options", { name: heading })}
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M6 12h.01M12 12h.01M18 12h.01" />
              </svg>
            </RowMenu>
          )}
          <AddButton
            label={t("notes.new")}
            menu
            onClick={(event) => {
              event.stopPropagation();
              openMenu(null, root, anchorOf(event.currentTarget));
            }}
          />
        </span>
      </div>
      {folders.status === "error" ? (
        <p className="tree__status">{t(ERROR_MESSAGES[folders.error.code])}</p>
      ) : folders.status === "ready" && rows.length === 0 ? (
        filter.trim() === "" ? (
          <p className="tree__status">
            <strong>{t("empty.notes.title")}</strong> {t("empty.notes.body")}
          </p>
        ) : (
          <p className="tree__status">{t("notes.noMatch")}</p>
        )
      ) : (
        <ul role="tree" aria-label={label} className="tree__list" onKeyDown={onKeyDown}>
          {rows.map((row, index) => {
            const isActive = row === active;
            const target = targetOf(row);
            // A closed project's folder, shown when the Notes menu says so, is labelled (R-3.6.60).
            const closedStatus = row.kind === "folder" ? closed.get(row.path) : undefined;
            // Who else has the note open (R-3.6.178): a mark that describes the row.
            const others = row.kind === "note" ? openElsewhere.filter((p) => p.note === row.path) : [];
            const liveId = `${id}-${String(index)}-live`;
            return (
              <li
                key={`${row.kind}:${row.path}`}
                id={`${id}-${String(index)}`}
                ref={(element) => {
                  if (element === null) items.current.delete(row.path);
                  else items.current.set(row.path, element);
                }}
                role="treeitem"
                aria-level={row.depth + 1}
                aria-expanded={row.kind === "folder" ? row.expanded : undefined}
                aria-selected={isActive}
                aria-describedby={others.length > 0 ? liveId : undefined}
                aria-current={(row.kind === "folder" ? row.index : row.path) === current ? "page" : undefined}
                tabIndex={isActive ? 0 : -1}
                className={`tree__row${dropTarget === row.path && row.kind === "folder" ? " tree__row--drop" : ""}${dimmed(row.path) ? " tree__row--closed" : ""}`}
                style={{ paddingInlineStart: `${String(indentOf(row.depth))}px` }}
                // Every row drags: a folder moves with all it holds (R-3.6.42).
                draggable
                onFocus={() => {
                  setFocused(row.path);
                }}
                onClick={(event) => {
                  event.stopPropagation();
                  setFocused(row.path);
                  activate(row, wantsNewTab(event, keyboard) ? "tab" : "here");
                }}
                onAuxClick={(event) => {
                  if (event.button !== 1 || (row.kind === "folder" && row.index === null)) return;
                  event.preventDefault();
                  event.stopPropagation();
                  activate(row, "tab");
                }}
                onContextMenu={(event) => {
                  event.preventDefault();
                  event.stopPropagation();
                  openMenu(target, row.kind === "folder" ? row.path : (row.parent ?? root), anchorAt({ x: event.clientX, y: event.clientY }));
                }}
                onDragStart={(event) => {
                  setDragged(row.path);
                  // It moves onto a folder, and links where it is dropped onto a note's text (R-3.6.100).
                  if (row.kind === "note") offerLink(event.dataTransfer, { kind: "note", vault: vault.id, path: row.path });
                  event.dataTransfer.effectAllowed = row.kind === "note" ? "linkMove" : "move";
                  event.dataTransfer.setData(NOTE_DRAG, row.path);
                }}
                onDragEnd={() => {
                  setDragged(null);
                  setDropTarget(null);
                }}
                {...dropProps(row.kind === "folder" ? row.path : (row.parent ?? root))}
              >
                {row.kind === "folder" ? (
                  <Chevron
                    open={row.expanded}
                    onToggle={() => {
                      setFocused(row.path);
                      toggle(row.path);
                    }}
                  />
                ) : (
                  <span className="tree__spacer" />
                )}
                <RowIcon kind={row.kind === "file" ? row.fileKind : row.kind} />
                <RowName name={row.name} path={row.path} />
                <LiveMark people={others} id={liveId} />
                {closedStatus !== undefined && (
                  <>
                    {" "}
                    <ProjectStatusLabel status={closedStatus} />
                  </>
                )}
                {row.kind === "folder" && projectAt.has(row.path) && (
                  <ProjectMark name={projectAt.get(row.path)?.title ?? row.name} href={projectHref(row.path) ?? ""} onNavigate={onNavigate} />
                )}
                <button
                  type="button"
                  className="tree__more"
                  tabIndex={-1}
                  aria-label={t("notes.actions", { name: row.name })}
                  aria-haspopup="menu"
                  onClick={(event) => {
                    event.stopPropagation();
                    openMenu(target, row.kind === "folder" ? row.path : (row.parent ?? root), anchorOf(event.currentTarget));
                  }}
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <path d="M6 12h.01M12 12h.01M18 12h.01" />
                  </svg>
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {menu !== null && (
        <AnchoredMenu
          anchor={menu.anchor}
          label={menu.target === null ? t("notes.new") : t("notes.actions", { name: menu.target.name })}
          items={menuItems(menu).map((item) => ("key" in item ? item : { key: item[0], label: item[0], onSelect: item[1] }))}
          onClose={(refocus) => {
            const from = menu.target?.path;
            setMenu(null);
            if (refocus && from !== undefined) items.current.get(from)?.focus();
          }}
        />
      )}
      {projectMenu.dialog}
      {dialog !== null && (dialog.kind === "newNote" || dialog.kind === "newFolder") && (
        <NameDialog
          title={t(dialog.kind === "newNote" ? "notes.newNoteTitle" : "notes.newFolderTitle", { folder: folderLabel(dialog.folder) })}
          onSave={(name) => void save(name)}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {procedureItems.dialog}
      {dialog?.kind === "newFromTemplate" && (
        <NewNoteFromTemplate
          vault={vault.id}
          folderLabel={folderLabel(dialog.folder)}
          onCreate={(name, template) => void createFromTemplate(dialog.folder, name, template)}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === "rename" && (
        <NameDialog
          title={t("notes.renameTitle", { name: dialog.target.name })}
          // The shown name: the file name, which is all Rename changes (R-3.6.42).
          initial={dialog.target.name}
          onSave={(name) => void save(name)}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      {dialog?.kind === "move" && (
        <MoveDialog
          name={dialog.target.name}
          folders={moveTargets(dialog.target)}
          onPick={(folder) => {
            const target = dialog.target;
            setDialog(null);
            void move(target, folder);
          }}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
      <input
        id={pickerId}
        type="file"
        multiple
        hidden
        aria-hidden="true"
        tabIndex={-1}
        onChange={(event) => {
          const files = Array.from(event.target.files ?? []);
          // The same file picked again is a new change.
          event.target.value = "";
          if (pickFolder !== null && files.length > 0) void addFiles(pickFolder, files);
        }}
      />
      {dialog?.kind === "delete" && (
        <DeleteDialog
          name={dialog.target.name}
          kind={dialog.target.kind}
          onConfirm={() => void remove(dialog.target)}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
    </div>
  );
}
