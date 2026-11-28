// The notes tree (06 "Notes tree", docs/proposals/projects-tasks-notes-ux.md §3): the vault's
// folders and notes from the core (`listFolders`), and every change to them as a core op through
// `applyOps`, so the core writes the files and history (E12, R-3.3.11).
import { useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { ApplyResult, NotePath, Op, VaultSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { ERROR_MESSAGES } from "../errors";
import { go } from "../go";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";
import { openEditorPaths, saveOpenEditor } from "../editor/openEditor";
import { MenuList, type MenuItem } from "../Menu";
import { AddButton } from "../AddButton";
import { DeleteDialog, MoveDialog, NameDialog } from "./NotesDialogs";
import { canMove, fileStem, folderPaths, isWithin, joinPath, loadExpanded, parentOf, renameExpanded, saveExpanded, treeRows, withoutFolders, type TreeRow } from "./tree";
import { hiddenProjectFolders, useProjectFilter } from "./projectFilter";
import { useProjectMenu } from "./ProjectStatus";

/** What a row's menu, or a dialog, acts on: a row, or a folder to make something in. */
interface Target {
  readonly kind: "folder" | "note";
  readonly path: string;
  readonly name: string;
}
type Dialogs =
  | { readonly kind: "newNote" | "newFolder"; readonly folder: string }
  | { readonly kind: "rename" | "move" | "delete"; readonly target: Target };
interface Menu {
  /** The row the menu is for; null for the tree's own "+" (new things at the top). */
  readonly target: Target | null;
  readonly folder: string;
  readonly x: number;
  readonly y: number;
}

/** The MIME type a dragged note carries (06: drag a note onto a folder to move it). */
const NOTE_DRAG = "application/x-vault-note";


/** Whether `op` renames, moves or deletes the note at `path` (itself, or a folder it is in). */
function touches(op: Op, path: string): boolean {
  if (op.kind === "rename_note" || op.kind === "rename_note_as" || op.kind === "move_note" || op.kind === "delete_note") return op.path === path;
  if (op.kind === "rename_folder" || op.kind === "rename_folder_as") return op.from !== "" && isWithin(path, op.from);
  if (op.kind === "delete_folder") return op.path !== "" && isWithin(path, op.path);
  return false;
}

/** Where the note at `path`, which `op` touches, is after `op`: its new path, or null when deleted. */
function pathAfter(op: Op, path: string, result: ApplyResult): string | null {
  const inFolder = (from: string, to: string) => `${to}${path.slice(from.length)}`;
  if (op.kind === "rename_note") return op.to;
  if (op.kind === "rename_note_as") return result.created ?? path;
  if (op.kind === "move_note") return joinPath(op.folder, path.slice(path.lastIndexOf("/") + 1));
  if (op.kind === "rename_folder") return inFolder(op.from, op.to);
  if (op.kind === "rename_folder_as") return result.created === null ? path : inFolder(op.from, result.created);
  return null;
}

/** Where the note now at `path` was before `op`, when `op` put it there (Undo takes it back); else null.
 * A folder op moved only the files it wrote (`result.files`, each at its new path): a note made in
 * the folder since stays where it is when the move is undone, and so does the editor (E13). */
function pathBefore(op: Op, path: string, result: ApplyResult): string | null {
  const inFolder = (from: string, to: string) => (isWithin(path, from) && result.files.some((f) => f.path === path) ? `${to}${path.slice(from.length)}` : null);
  if (op.kind === "move_note") return path === joinPath(op.folder, op.path.slice(op.path.lastIndexOf("/") + 1)) ? op.path : null;
  if (op.kind === "rename_note") return path === op.to ? op.path : null;
  if (op.kind === "rename_note_as") return result.created !== null && path === result.created ? op.path : null;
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

function RowIcon({ kind }: { readonly kind: "folder" | "note" }) {
  return (
    <svg className="tree__icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d={kind === "folder" ? "M4 7h6l2 2h8v10H4z" : "M6 3h9l4 4v14H6z"} />
    </svg>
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
}: {
  readonly vault: VaultSummary;
  /** The sidebar's tree: a project folder the Projects filter leaves out is not shown (R-3.6.60). */
  readonly followFilter?: boolean;
  /** The heading the "+" sits beside (the sidebar's Notes tab: "Notes", or the vault's name). */
  readonly heading?: string;
  /** The filter typed above every tree of the Notes tab; without it the tree has its own field. */
  readonly filter?: string;
  /** The folder the tree starts at: the vault's root, or a project's folder (its Notes tab). */
  readonly root?: string;
  readonly label: string;
  /** The note open in the editor, marked in the tree. */
  readonly current?: string | undefined;
  /** After a note is opened (the phone drawer closes). */
  readonly onNavigate?: () => void;
}) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const toast = useToast();
  const inVault = useInVault();
  const { revision, bump } = useAppState();
  const id = useId();
  const storageId = `${vault.id}|${root}`;
  const folders = useLoad(() => core.listFolders(vault.id, root === "" ? undefined : (root as NotePath)), [core, vault.id, root, revision]);
  const [expanded, setExpanded] = useState<Set<string>>(() => loadExpanded(storageId));
  const [ownFilter, setFilter] = useState("");
  const filter = shared ?? ownFilter;
  // Project folders carry a mark that opens the project (R-3.6.41), matched by folder.
  const projects = useLoad(() => core.listProjects({ kind: "vault", vault: vault.id }), [core, vault.id, revision]);
  const projectAt = useMemo(() => new Map((projects.status === "ready" ? projects.value : []).map((p) => [p.folder, p])), [projects]);
  const [projectFilter] = useProjectFilter();
  const hidden = useMemo(() => {
    if (!followFilter || projects.status !== "ready") return new Set<string>();
    const prefix = `${vault.id}|`;
    return new Set([...hiddenProjectFolders(projects.value, projectFilter)].filter((k) => k.startsWith(prefix)).map((k) => k.slice(prefix.length)));
  }, [followFilter, projects, projectFilter, vault.id]);
  // R-3.6.61: a project folder's menu offers its status actions.
  const projectMenu = useProjectMenu();
  const projectHref = (folder: string) => {
    const project = projectAt.get(folder);
    return project === undefined ? null : formatHash({ section: "projects", key: project.key, ...inVault(vault.id) });
  };
  const [focused, setFocused] = useState<string | null>(null);
  const [menu, setMenu] = useState<Menu | null>(null);
  const [dialog, setDialog] = useState<Dialogs | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [dragged, setDragged] = useState<string | null>(null);
  const items = useRef(new Map<string, HTMLLIElement>());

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

  const open = (path: string) => {
    go(formatHash({ section: "notes", path, ...inVault(vault.id) }));
    onNavigate?.();
  };

  /** A click or Enter: a note opens; a folder opens its `index.md`, or opens and closes without
   * one (R-3.6.41, assumed 2026-11-27). */
  const activate = (row: TreeRow) => {
    if (row.kind === "note") open(row.path);
    else if (row.index !== null) open(row.index);
    else toggle(row.path);
  };

  const reason = (error: unknown) => t(ERROR_MESSAGES[toCoreError(error).code]);

  /** Sends one op; a refusal is said in words. An op on the note open in the editor (or on a
   * folder it is in) saves the editor's unsaved text first, and then the editor follows the note
   * to its new path, or leaves it when it is deleted, so no save writes the old path again (E13). */
  const write = async (op: Op, name: string): Promise<ApplyResult | null> => {
    const opened = current !== undefined && touches(op, current) ? current : null;
    if (opened !== null) {
      const unsaved = await saveOpenEditor(vault.id, opened);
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

  const remove = async (target: Target) => {
    setDialog(null);
    const op: Op = target.kind === "note" ? { kind: "delete_note", path: target.path as NotePath } : { kind: "delete_folder", path: target.path };
    const result = await write(op, target.name);
    if (result !== null) toast({ text: t("notes.deleted", { name: target.name }), undo: undoAll(op, result, target.name) });
  };

  const targetOf = (row: TreeRow): Target => ({ kind: row.kind, path: row.path, name: row.name });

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
    switch (event.key) {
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
        openMenu(targetOf(active), active.kind === "folder" ? active.path : (active.parent ?? root), menuAt(items.current.get(active.path) ?? document.body));
        return;
    }
  };

  const openMenu = (target: Target | null, folder: string, at: { x: number; y: number }) => {
    setMenu({ target, folder, ...at });
  };
  const menuAt = (element: Element) => {
    const box = element.getBoundingClientRect();
    return { x: box.left, y: box.bottom };
  };

  const dropProps = (folder: string) => ({
    onDragOver: (event: React.DragEvent) => {
      if (dragged === null || !canMove("note", dragged, folder)) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "move";
      setDropTarget(folder);
    },
    onDragLeave: () => {
      setDropTarget((d) => (d === folder ? null : d));
    },
    onDrop: (event: React.DragEvent) => {
      event.preventDefault();
      event.stopPropagation();
      setDropTarget(null);
      const row = rows.find((r) => r.path === dragged);
      setDragged(null);
      if (row !== undefined) void move(targetOf(row), folder);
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
      [t("notes.newFolder"), () => { setDialog({ kind: "newFolder", folder: m.folder }); }],
    ];
    const target = m.target;
    if (target === null) return make;
    const project = target.kind === "folder" ? projectHref(target.path) : null;
    // Every folder is marked or unmarked as a project from here (R-3.6.43, R-3.10.22); the
    // tree's own top level has no row, so the vault's root offers neither.
    const marking: Op = { kind: project === null ? "mark_project" : "unmark_project", folder: target.path };
    const summary = target.kind === "folder" ? projectAt.get(target.path) : undefined;
    const own: (readonly [string, () => void] | MenuItem)[] = [
      ...(project === null ? [] : ([[t("notes.openProjectItem"), () => { go(project); onNavigate?.(); }]] as const)),
      ...(summary === undefined ? [] : projectMenu.items(summary, projects.status === "ready" ? projects.value : [])),
      ...(target.kind === "folder"
        ? ([[t(project === null ? "notes.markProject" : "notes.unmarkProject"), () => void write(marking, target.name)]] as const)
        : []),
      [t("notes.rename"), () => { setDialog({ kind: "rename", target }); }],
      [t("notes.moveTo"), () => { setDialog({ kind: "move", target }); }],
      [t("notes.delete"), () => { setDialog({ kind: "delete", target }); }],
    ];
    return target.kind === "folder" ? [...make, ...own] : own;
  };

  return (
    <div className="tree" {...dropProps(root)}>
      <div className={heading === undefined ? "tree__bar" : "section-head"}>
        {heading !== undefined && <h2 className="section-head__title">{heading}</h2>}
        {shared === undefined && (
          <input
            type="search"
            className="tree__filter"
            aria-label={t("notes.filter")}
            placeholder={t("notes.filter")}
            value={filter}
            onChange={(event) => {
              setFilter(event.target.value);
            }}
          />
        )}
        <AddButton
          label={t("notes.new")}
          menu
          onClick={(event) => {
            event.stopPropagation();
            openMenu(null, root, menuAt(event.currentTarget));
          }}
        />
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
                aria-current={(row.kind === "note" ? row.path : row.index) === current ? "page" : undefined}
                tabIndex={isActive ? 0 : -1}
                className={`tree__row${dropTarget === row.path && row.kind === "folder" ? " tree__row--drop" : ""}`}
                style={{ paddingInlineStart: `${String(4 + row.depth * 14)}px` }}
                draggable={row.kind === "note"}
                onFocus={() => {
                  setFocused(row.path);
                }}
                onClick={(event) => {
                  event.stopPropagation();
                  setFocused(row.path);
                  activate(row);
                }}
                onContextMenu={(event) => {
                  event.preventDefault();
                  event.stopPropagation();
                  openMenu(target, row.kind === "folder" ? row.path : (row.parent ?? root), { x: event.clientX, y: event.clientY });
                }}
                onDragStart={(event) => {
                  setDragged(row.path);
                  event.dataTransfer.effectAllowed = "move";
                  event.dataTransfer.setData(NOTE_DRAG, row.path);
                }}
                onDragEnd={() => {
                  setDragged(null);
                  setDropTarget(null);
                }}
                {...(row.kind === "folder" ? dropProps(row.path) : {})}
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
                <RowIcon kind={row.kind} />
                <span className="tree__name">{row.name}</span>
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
                    openMenu(target, row.kind === "folder" ? row.path : (row.parent ?? root), menuAt(event.currentTarget));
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
        <MenuList
          label={menu.target === null ? t("notes.new") : t("notes.actions", { name: menu.target.name })}
          items={menuItems(menu).map((item) => ("key" in item ? item : { key: item[0], label: item[0], onSelect: item[1] }))}
          className="menu"
          itemClassName="menu__item"
          style={{ left: menu.x, top: menu.y }}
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
      {dialog?.kind === "delete" && (
        <DeleteDialog
          name={dialog.target.name}
          folder={dialog.target.kind === "folder"}
          onConfirm={() => void remove(dialog.target)}
          onClose={() => {
            setDialog(null);
          }}
        />
      )}
    </div>
  );
}
