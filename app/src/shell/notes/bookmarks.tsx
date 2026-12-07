// SPDX-License-Identifier: AGPL-3.0-or-later
// Bookmarks (R-3.6.105; docs/proposals/notes-round.md §3.5): the links of the vault's bookmarks
// note (R-3.3.99), shown as a section at the top of the Notes tab, and "Bookmark" / "Remove
// bookmark" in the menus where a note, a view or a file is. The core reads and writes the note;
// the app only asks for the list and sends the ops.
import { useCallback, useEffect, useId, useMemo, useRef, useState, type DragEvent, type KeyboardEvent } from "react";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { Bookmark, LinkQuery, LinkTo, NotePath, Op, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatHash, type Route } from "../../routing/routes";
import { matchesChord } from "../../shortcuts/keymap";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { useOpenWebLink } from "../openLink";
import { useOpenVaultFile } from "../attachments/Attachments";
import { fileNameOf } from "../attachments/files";
import { useAppState, useInVault, type AppState, useRevision } from "../AppState";
import { ERROR_MESSAGES } from "../errors";
import { GLYPHS } from "../format";
import { go } from "../go";
import type { MenuItem } from "../Menu";
import { RowMenu } from "../tasks/RowMenu";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";

/** Whether `bookmark` points at `target`: the same note (and heading, letter case aside) or file. */
export function pointsAt(bookmark: Bookmark, target: LinkTo): boolean {
  const state = bookmark.state;
  if (target.kind === "note") {
    const want = target.heading ?? null;
    const have = bookmark.link.heading ?? null;
    return state.kind === "note" && state.path === target.path && (want === null ? have === null : have !== null && have.toLowerCase() === want.toLowerCase());
  }
  if (target.kind === "file") return state.kind === "file" && state.path === target.path;
  return false;
}

/** What a bookmark is called in the list: its own text, else what its link's chip would show
 * (a note's title, `Title › Heading`, a file's name), else the link as written for a missing one. */
export function bookmarkLabel(bookmark: Bookmark): string {
  if (bookmark.text !== null && bookmark.text !== "") return bookmark.text;
  const { state, link } = bookmark;
  const heading = link.heading ?? null;
  switch (state.kind) {
    case "note":
      return heading === null ? state.title : `${state.title} › ${heading}`;
    case "file":
      return fileNameOf(state.path);
    case "web":
      return state.address;
    case "task":
      return state.title;
    case "missing":
      return heading === null ? link.target : `${link.target}#${heading}`;
  }
}

/**
 * Where a bookmark goes when moved one place up (-1) or down (+1) in `items` (R-3.6.105): the
 * `move_bookmark` op's line, with its link (so a stale line is refused, R-3.3.99), and the bookmark it goes before (null: the end); null when it is
 * already first or last.
 */
export function moveBy(items: readonly Bookmark[], index: number, delta: -1 | 1): Extract<Op, { kind: "move_bookmark" }> | null {
  const item = items[index];
  if (item === undefined) return null;
  if (delta === -1) {
    const before = items[index - 1];
    return before === undefined ? null : { kind: "move_bookmark", line: item.line, link: item.link, before: before.line };
  }
  if (index + 1 >= items.length) return null;
  const after = items[index + 2];
  return { kind: "move_bookmark", line: item.line, link: item.link, before: after === undefined ? null : after.line };
}

/** What the bookmark hooks need of the app's state: given, so the shell (which holds the state
 * before it provides it) can use them too. */
export type BookmarkState = Pick<AppState, "revision" | "bump">;

/** The bookmark being dragged: its line, and its link, which the move carries (R-3.3.99). */
interface Dragged {
  readonly vault: VaultId;
  readonly line: number;
  readonly link: LinkQuery;
}

/** Sends bookmark ops, then reloads; a failure is said in a toast. */
function useBookmarkWrite({ bump }: BookmarkState): (vault: VaultId, op: Op) => Promise<boolean> {
  const core = useCore();
  const toast = useToast();
  const t = useT();
  return useCallback(
    (vault: VaultId, op: Op) =>
      core.applyOps(vault, [op]).then(
        () => {
          bump();
          return true;
        },
        (raw: unknown) => {
          toast({ text: t("bookmarks.failed", { reason: t(ERROR_MESSAGES[toCoreError(raw).code]) }) });
          return false;
        },
      ),
    [core, bump, toast, t],
  );
}

/** One vault's bookmarks, read again on every change; empty while loading or without a vault. */
export function useBookmarks({ revision }: BookmarkState, vault: VaultId | null): readonly Bookmark[] {
  const core = useCore();
  const loaded = useLoad(() => (vault === null ? Promise.resolve(null) : core.bookmarks(vault)), [core, vault, revision]);
  return loaded.status === "ready" && loaded.value !== null ? loaded.value.items : [];
}

/**
 * "Bookmark" or, when it is bookmarked, "Remove bookmark", for a menu where `target` is (a note's
 * "…", a tree row's, a view's, a file's; R-3.6.105); null without a vault.
 */
export function useBookmarkItem(state: BookmarkState, vault: VaultId | null, target: LinkTo | null): MenuItem | null {
  const item = useBookmarkItems(state, vault);
  return target === null ? null : item(target);
}

/** The same item for many targets at once (the notes tree's rows), from one load. */
export function useBookmarkItems(state: BookmarkState, vault: VaultId | null): (target: LinkTo) => MenuItem | null {
  const t = useT();
  const items = useBookmarks(state, vault);
  const write = useBookmarkWrite(state);
  return useCallback(
    (target: LinkTo) => {
      if (vault === null) return null;
      const found = items.find((b) => pointsAt(b, target));
      return found === undefined
        ? { key: "bookmark", label: t("bookmarks.add"), onSelect: () => void write(vault, { kind: "bookmark", target }) }
        : { key: "unbookmark", label: t("bookmarks.remove"), onSelect: () => void write(vault, { kind: "unbookmark", line: found.line, link: found.link }) };
    },
    [vault, items, write, t],
  );
}

/** A bookmark's identity across reloads (its line changes when another moves). */
function identity(vault: VaultId, b: Bookmark): string {
  return `${vault}|${b.link.kind}|${b.link.target}|${b.link.heading ?? ""}`;
}

/** One bookmark row: its link (or its name, marked missing), its "…" menu, drag and keys to move it. */
function BookmarkRow({
  vault,
  bookmark,
  index,
  items,
  views,
  current,
  t,
  onNavigate,
  onMoved,
  dragged,
  setDragged,
}: {
  readonly vault: VaultId;
  readonly bookmark: Bookmark;
  readonly index: number;
  readonly items: readonly Bookmark[];
  readonly views: ReadonlySet<string>;
  readonly current: boolean;
  readonly t: ReturnType<typeof useT>;
  readonly onNavigate: () => void;
  readonly onMoved: (key: string) => void;
  readonly dragged: Dragged | null;
  readonly setDragged: (d: Dragged | null) => void;
}) {
  const inVault = useInVault();
  const write = useBookmarkWrite(useAppState());
  const openFile = useOpenVaultFile();
  const openWebLink = useOpenWebLink();
  const keys = useKeyboardPlatform();
  const label = bookmarkLabel(bookmark);
  const state = bookmark.state;
  const move = (delta: -1 | 1) => {
    const op = moveBy(items, index, delta);
    if (op === null) return;
    void write(vault, op).then((ok) => {
      if (ok) onMoved(identity(vault, bookmark));
    });
  };
  const onKeyDown = (event: KeyboardEvent) => {
    // Mod+Shift+Up/Down moves the focused bookmark (R-3.6.105): Alt-free, as every app chord is (R-3.6.3).
    for (const [key, delta] of [["arrowup", -1], ["arrowdown", 1]] as const) {
      if (matchesChord(event, { key, mod: true, shift: true }, keys)) {
        event.preventDefault();
        move(delta);
      }
    }
  };
  const menu: MenuItem[] = [
    ...(index > 0 ? [{ key: "up", label: t("bookmarks.moveUp"), onSelect: () => { move(-1); } }] : []),
    ...(index + 1 < items.length ? [{ key: "down", label: t("bookmarks.moveDown"), onSelect: () => { move(1); } }] : []),
    { key: "remove", label: t("bookmarks.remove"), onSelect: () => void write(vault, { kind: "unbookmark", line: bookmark.line, link: bookmark.link }) },
  ];
  const drop = {
    onDragOver: (event: DragEvent) => {
      if (dragged?.vault !== vault) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "move";
    },
    onDrop: (event: DragEvent) => {
      event.preventDefault();
      if (dragged?.vault !== vault || dragged.line === bookmark.line) return;
      const { line, link } = dragged;
      setDragged(null);
      void write(vault, { kind: "move_bookmark", line, link, before: bookmark.line });
    },
  };
  let link;
  if (state.kind === "note" || (state.kind === "file" && state.file_kind !== "other")) {
    const route = state.kind === "note" && views.has(state.path) ? { section: "views" as const, path: state.path } : { section: "notes" as const, path: state.path };
    link = (
      <a className="nav__subitem" href={formatHash({ ...route, ...inVault(vault) })} aria-current={current ? "page" : undefined} onClick={onNavigate} onKeyDown={onKeyDown} data-bookmark={identity(vault, bookmark)}>
        {label}
      </a>
    );
  } else if (state.kind === "task") {
    // A hand-written `- [[@id]]` (R-3.3.99): the task's note at its line, as a task link's chip opens.
    link = (
      <a className="nav__subitem" href={formatHash({ section: "notes", path: state.path, line: state.line, ...inVault(vault) })} onClick={onNavigate} onKeyDown={onKeyDown} data-bookmark={identity(vault, bookmark)}>
        {label}
      </a>
    );
  } else if (state.kind === "file" || state.kind === "web") {
    link = (
      <button
        type="button"
        className="nav__subitem nav__bookmark-button"
        onKeyDown={onKeyDown}
        data-bookmark={identity(vault, bookmark)}
        onClick={() => {
          if (state.kind === "file") openFile(vault, state.path);
          else openWebLink(state.address);
        }}
      >
        {label}
      </button>
    );
  } else {
    // A bookmark whose target is gone stays listed, marked, with "Remove bookmark" (R-3.6.105).
    link = (
      <span className="nav__subitem nav__subitem--missing">
        {label} <span className="nav__missing">{t("bookmarks.missing")}</span>
      </span>
    );
  }
  return (
    <li
      className={`nav__bookmark${dragged?.vault === vault && dragged.line === bookmark.line ? " nav__bookmark--dragged" : ""}`}
      draggable
      onDragStart={(event) => {
        event.dataTransfer.effectAllowed = "move";
        setDragged({ vault, line: bookmark.line, link: bookmark.link });
      }}
      onDragEnd={() => {
        setDragged(null);
      }}
      {...drop}
    >
      {link}
      <RowMenu label={t("bookmarks.menu", { name: label })} items={menu} className="nav__bookmark-menu" tabbable>
        <span aria-hidden="true">{GLYPHS.more}</span>
      </RowMenu>
    </li>
  );
}

/**
 * The Notes tab's "Bookmarks" (R-3.6.105): each open vault's bookmarks in the note's order, hidden
 * while there are none; its "…" opens the bookmarks note ("Edit bookmarks").
 */
export function BookmarksSection({ route, onNavigate }: { readonly route: Route; readonly onNavigate: () => void }) {
  const t = useT();
  const core = useCore();
  const inVault = useInVault();
  // The chosen vault's bookmarks, or every open vault's (R-3.6.149, assumed 2026-12-07).
  const { shown: scope, vaults, vault } = useAppState();
  const headingId = useId();
  const list = useRef<HTMLDivElement>(null);
  const [dragged, setDragged] = useState<Dragged | null>(null);
  const [focusAfter, setFocusAfter] = useState<string | null>(null);
  const shown = useMemo(() => (vaults ?? []).filter((v) => scope.kind === "all" || v.id === scope.vault), [vaults, scope]);
  const notesRev = useRevision("notes", "files");
  const loaded = useLoad(() => Promise.all(shown.map((v) => core.bookmarks(v.id).catch(() => null))), [core, shown, notesRev]);
  const views = useLoad(() => core.listViews(scope), [core, scope, notesRev]);
  const viewPaths = useMemo(() => new Map((views.status === "ready" ? views.value : []).map((v) => [`${v.vault}|${v.path}`, true])), [views]);
  const all = useMemo(() => (loaded.status === "ready" ? loaded.value.filter((b) => b !== null) : []), [loaded]);
  // After a move, focus stays on the moved bookmark once the list is read again.
  useEffect(() => {
    if (focusAfter === null) return;
    const el = list.current?.querySelector<HTMLElement>(`[data-bookmark="${CSS.escape(focusAfter)}"]`);
    if (el !== null && el !== undefined) {
      el.focus();
      setFocusAfter(null);
    }
  }, [all, focusAfter]);
  if (all.every((b) => b.items.length === 0)) return null;
  const openVault = route.section === "notes" || route.section === "views" ? (route.vault ?? vault?.id) : undefined;
  const openPath = route.section === "notes" || route.section === "views" ? route.path : undefined;
  const editable = all.find((b) => b.items.length > 0) ?? all[0];
  const several = all.filter((b) => b.items.length > 0).length > 1;
  return (
    <nav className="sidebar__group sidebar__bookmarks" aria-labelledby={headingId}>
      <div className="section-head">
        <h2 id={headingId} className="section-head__title">
          {t("bookmarks.title")}
        </h2>
        {editable !== undefined && (
          <span className="section-head__actions">
            <RowMenu
              label={t("bookmarks.options")}
              items={[
                {
                  key: "edit",
                  label: t("bookmarks.edit"),
                  onSelect: () => {
                    go(formatHash({ section: "notes", path: editable.path, ...inVault(editable.vault) }));
                    onNavigate();
                  },
                },
              ]}
              tabbable
              className="section-head__menu"
              buttonClassName="add-button"
              title={t("bookmarks.options")}
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M6 12h.01M12 12h.01M18 12h.01" />
              </svg>
            </RowMenu>
          </span>
        )}
      </div>
      <div ref={list}>
        {all
          .filter((b) => b.items.length > 0)
          .map((b) => {
            const name = vaults?.find((v) => v.id === b.vault)?.name ?? b.vault;
            const views = new Set(b.items.flatMap((i) => (i.state.kind === "note" && viewPaths.has(`${b.vault}|${i.state.path}`) ? [i.state.path] : [])));
            return (
              <div key={b.vault}>
                {several && <p className="nav__bookmarks-vault">{name}</p>}
                <ul className="nav__subitems nav__bookmarks" aria-label={several ? name : t("bookmarks.title")}>
                  {b.items.map((item, index) => (
                    <BookmarkRow
                      key={`${b.vault}|${String(item.line)}`}
                      vault={b.vault}
                      bookmark={item}
                      index={index}
                      items={b.items}
                      views={views}
                      current={openVault === b.vault && "path" in item.state && item.state.path === (openPath as NotePath | undefined)}
                      t={t}
                      onNavigate={onNavigate}
                      onMoved={setFocusAfter}
                      dragged={dragged}
                      setDragged={setDragged}
                    />
                  ))}
                </ul>
              </div>
            );
          })}
      </div>
    </nav>
  );
}
