// SPDX-License-Identifier: AGPL-3.0-or-later
// The sidebar's sections (06 "Information architecture"): Projects in the Tasks tab, with its "+"
// and the project folders, and the Notes tab: the recent notes and the notes tree of each open
// vault, narrowed by typing in a tree (the "Filtering: …" chip above them, ./TreeFilter.tsx) (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
import { useId, useMemo, useRef, useState, type ReactNode } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { NotePath, ProjectSummary, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatHash, type Route } from "../../routing/routes";
import { AddButton } from "../AddButton";
import { useAppState, useInVault, useScopedRevision } from "../AppState";
import { matchesWords } from "../commands";
import { ERROR_MESSAGES } from "../errors";
import { go } from "../go";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";
import { NotesTree } from "./NotesTree";
import { NewProjectDialog } from "./ProjectFolder";
import { createProject } from "./projects";
import { useRecentNotes } from "./recent";
import { DailyNoteRow } from "./daily";
import { BookmarksSection } from "./bookmarks";
import { SidebarProcedures } from "./procedures";
import { GLYPHS } from "../format";
import { RowMenu } from "../tasks/RowMenu";
import { pickableProjects, shownStatus } from "./projectFilter";
import { ProjectStatusLabel, useProjectMenu } from "./ProjectStatus";
import { FilterChip, focusTreeIn, useTreeFilter } from "./TreeFilter";
import { asksForMenu, useItemMenu, usePlaceItems } from "../ui/contextMenu";
import type { Point } from "../ui/AnchoredPopover";
import { forgetNote } from "./recent";
import { revealInTree } from "./reveal";
import { useCopyLink } from "../links/copyLink";

/** "New project": asks for a name only, has the core make the project's folder at the vault's
 * top level (R-3.6.43, docs/decisions/2026-12-04-new-project-asks-only-for-a-name.md), and opens
 * the project. In the
 * sidebar it is the "+" beside Projects (`add`), on the Projects page a button with its name. */
export function NewProjectButton({ onNavigate, add = false }: { readonly onNavigate?: () => void; readonly add?: boolean }) {
  const t = useT();
  const core = useCore();
  const toast = useToast();
  const inVault = useInVault();
  // The project goes to the vault new things go to: the chosen one, else the first (R-3.6.149).
  const { target: vault, bump } = useAppState();
  const [asking, setAsking] = useState(false);
  if (vault === null) return null;
  return (
    <>
      {add ? (
        <AddButton
          label={t("project.new")}
          onClick={() => {
            setAsking(true);
          }}
        />
      ) : (
        <button
          type="button"
          className="button button--primary"
          onClick={() => {
            setAsking(true);
          }}
        >
          <svg className="button__icon" viewBox="0 0 24 24" aria-hidden="true">
            <path d="M12 5v14M5 12h14" />
          </svg>
          {t("project.new")}
        </button>
      )}
      {asking && (
        <NewProjectDialog
          onClose={() => {
            setAsking(false);
          }}
          onSave={(name) => {
            setAsking(false);
            createProject(core, vault.id, name).then(
              (project) => {
                bump();
                if (project !== null) {
                  go(formatHash({ section: "projects", key: project.key, ...inVault(project.vault) }));
                  onNavigate?.();
                }
              },
              (error: unknown) => {
                toast({ text: t("notes.failed", { name, reason: t(ERROR_MESSAGES[toCoreError(error).code]) }) });
              },
            );
          }}
        />
      )}
    </>
  );
}

/** A project in the sidebar's list: its link, its status when not active, and its "…" menu. A
 * right-click on the row, or the menu key on its link, opens the same menu with Open, Open in new
 * tab and Open to the side above its actions (R-3.6.61, R-3.6.148). */
function SidebarProject({
  project,
  all,
  current,
  onNavigate,
  menuItems,
}: {
  readonly project: ProjectSummary;
  readonly all: readonly ProjectSummary[];
  readonly current: boolean;
  readonly onNavigate: () => void;
  readonly menuItems: ReturnType<typeof useProjectMenu>["items"];
}) {
  const t = useT();
  const inVault = useInVault();
  const placeItems = usePlaceItems();
  // Closed, opened by its "…", or opened by a right-click or the menu key (with the place's items).
  const [open, setOpen] = useState<"closed" | "button" | "context">("closed");
  // Where a right-click was: the menu opens there (R-3.6.157); null when a key opened it.
  const [at, setAt] = useState<Point | null>(null);
  const link = useRef<HTMLAnchorElement>(null);
  const countId = useId();
  const route: Route = { section: "projects", key: project.key, ...inVault(project.vault) };
  const own = menuItems(project, all);
  const items = open === "context" ? [...placeItems(route, onNavigate), ...own.map((item, i) => (i === 0 ? { ...item, separator: true } : item))] : own;
  return (
    <li
      className="nav__project"
      onContextMenu={(event) => {
        event.preventDefault();
        setAt({ x: event.clientX, y: event.clientY });
        setOpen("context");
      }}
    >
      <a
        ref={link}
        className="nav__subitem"
        href={formatHash(route)}
        aria-current={current ? "page" : undefined}
        aria-describedby={project.open_tasks > 0 ? countId : undefined}
        onClick={onNavigate}
        onKeyDown={(event) => {
          if (!asksForMenu(event)) return;
          event.preventDefault();
          setAt(null);
          setOpen("context");
        }}
      >
        {/* Its open tasks, sub-projects included (R-3.6.60): a number to see, a sentence to hear. */}
        {project.open_tasks > 0 && (
          <span className="nav__count" aria-hidden="true">
            {project.open_tasks}
          </span>
        )}
        {project.title}
        {shownStatus(project, all) !== "active" && (
          <>
            {" "}
            <ProjectStatusLabel status={shownStatus(project, all)} />
          </>
        )}
      </a>
      {/* Only the link's description: hidden, so a screen reader in browse mode doesn't read it again after the link. */}
      {project.open_tasks > 0 && (
        <span id={countId} hidden>
          {t("project.openTasks", { count: project.open_tasks })}
        </span>
      )}
      <RowMenu
        label={t("project.menu", { title: project.title })}
        items={items}
        className="nav__project-menu"
        tabbable
        open={open !== "closed"}
        at={open === "context" ? at : null}
        onOpenChange={(next) => {
          setOpen(next ? "button" : "closed");
          // Opened on the project itself (right-click, the menu key, Shift+F10): Escape gives the
          // project the focus back (R-3.6.148), not the "…" the menu just refocused.
          const menuButton = link.current?.parentElement?.querySelector(".row-menu__button");
          if (!next && open === "context" && document.activeElement !== null && document.activeElement === menuButton) link.current?.focus();
        }}
      >
        <span aria-hidden="true">{GLYPHS.more}</span>
      </RowMenu>
    </li>
  );
}

export function SidebarProjects({ route, onNavigate, icon }: { readonly route: Route; readonly onNavigate: () => void; readonly icon: ReactNode }) {
  const t = useT();
  const core = useCore();
  // The chosen vault's projects, or every open vault's (R-3.6.149, assumed 2026-12-07).
  const { shown: scope, vault } = useAppState();
  // Each row ends with its open tasks (R-3.6.60), which a tick in any of the project's notes changes.
  const projectsRev = useScopedRevision(scope, "projects", "notes");
  const projects = useLoad(() => core.listProjects(scope), [core, scope, projectsRev]);
  const menu = useProjectMenu();
  const all = projects.status === "ready" ? projects.value : [];
  // R-3.6.60: active and paused projects only, with no filter; the Projects page has one
  // (docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md).
  const shown = pickableProjects(all);
  const current = route.section === "projects" ? route.key : undefined;
  // The open project is the route's vault's: another vault's project of that key is not it.
  const currentVault = route.section === "projects" ? (route.vault ?? vault?.id) : undefined;
  const places = useItemMenu();
  const placeItems = usePlaceItems();
  return (
    <>
      <div className="nav__row">
        <a
          className="nav__item"
          href={formatHash({ section: "projects" })}
          aria-current={route.section === "projects" ? "page" : undefined}
          onClick={onNavigate}
          {...places.bind(t("context.placeActions", { name: t("nav.projects") }), () => placeItems({ section: "projects" }, onNavigate))}
        >
          {icon}
          <span>{t("nav.projects")}</span>
        </a>
        <NewProjectButton onNavigate={onNavigate} add />
      </div>
      {shown.length > 0 && (
        <ul className="nav__subitems nav__sub" aria-label={t("nav.projects")}>
          {shown.map((p) => (
            <SidebarProject key={`${p.vault}:${p.key}`} project={p} all={all} current={current === p.key && currentVault === p.vault} onNavigate={onNavigate} menuItems={menu.items} />
          ))}
        </ul>
      )}
      {menu.dialog}
      {places.menu}
    </>
  );
}

/**
 * The Notes tab's "Recent": the notes last opened on this device that still exist, newest first.
 * Only those few notes are read for their titles, never the vault's whole list of notes: it is
 * read again on every change, while a note is being edited.
 */
function RecentNotes({ route, filter, onNavigate }: { readonly route: Route; readonly filter: string; readonly onNavigate: () => void }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const inVault = useInVault();
  // The chosen vault's recent notes, or every open vault's (R-3.6.149, assumed 2026-12-07).
  const { shown: scope, vault } = useAppState();
  const recent = useRecentNotes();
  const headingId = useId();
  const inScope = useMemo(() => recent.filter((n) => scope.kind === "all" || n.vault === scope.vault), [recent, scope]);
  const notesRev = useScopedRevision(scope, "notes", "files");
  const notes = useLoad(
    () =>
      Promise.all(
        inScope.map((n) =>
          core.readNote(n.vault as VaultId, n.path as NotePath).then(
            (doc) => [`${n.vault}|${n.path}`, doc.parsed.title] as const,
            // A note gone (or a vault not open) is left out.
            () => null,
          ),
        ),
      ),
    [core, inScope, notesRev],
  );
  const titles = useMemo(() => new Map((notes.status === "ready" ? notes.value : []).filter((e) => e !== null)), [notes]);
  const menu = useItemMenu();
  const placeItems = usePlaceItems();
  const copyLink = useCopyLink();
  /** A recent note's menu (R-3.6.148): the place's items, then Copy link, Show in notes tree and Remove from Recent. */
  const itemsOf = (n: { readonly vault: string; readonly path: string }) => [
    ...placeItems({ section: "notes", path: n.path, ...inVault(n.vault) }, onNavigate),
    {
      key: "copyLink",
      label: t("link.copy"),
      separator: true,
      onSelect: () => {
        copyLink({ kind: "note", vault: n.vault as VaultId, path: n.path as NotePath });
      },
    },
    {
      key: "reveal",
      label: t("context.showInTree"),
      onSelect: () => {
        revealInTree(n.vault, n.path);
      },
    },
    {
      key: "forget",
      label: t("context.removeFromRecent"),
      onSelect: () => {
        forgetNote(n.vault, n.path);
      },
    },
  ];
  const openVault = route.section === "notes" ? (route.vault ?? vault?.id) : undefined;
  const openPath = route.section === "notes" ? route.path : undefined;
  const shown = inScope.flatMap((n) => {
    const title = titles.get(`${n.vault}|${n.path}`);
    return title === undefined || !matchesWords(title, filter, intl.locale) ? [] : [{ ...n, title }];
  });
  if (shown.length === 0) return null;
  return (
    <section className="sidebar__group" aria-labelledby={headingId}>
      <h2 id={headingId} className="section-head__title">
        {t("notes.recent")}
      </h2>
      <ul className="nav__subitems" aria-labelledby={headingId}>
        {shown.map((n) => (
          <li key={`${n.vault}|${n.path}`}>
            <a
              className="nav__subitem"
              href={formatHash({ section: "notes", path: n.path, ...inVault(n.vault) })}
              aria-current={openVault === n.vault && openPath === n.path ? "page" : undefined}
              onClick={onNavigate}
              {...menu.bind(t("context.placeActions", { name: n.title }), () => itemsOf(n))}
            >
              {n.title}
            </a>
          </li>
        ))}
      </ul>
      {menu.menu}
    </section>
  );
}

/** The Notes tab (R-3.6.1): "Today's note" (R-3.6.103), the bookmarks (R-3.6.105), the recent notes, then the notes tree of each open vault with its "+"
 * (under the vault's name when several are open); one filter, started by typing in any tree or
 * from a tree's filter icon, narrows them all, its chip above them. */
export function SidebarNotes({ route, onNavigate }: { readonly route: Route; readonly onNavigate: () => void }) {
  const t = useT();
  const { vaults, vault, chosen } = useAppState();
  const filter = useTreeFilter();
  const container = useRef<HTMLDivElement>(null);
  const several = (vaults?.length ?? 0) > 1;
  const current = route.section === "notes" ? route.path : undefined;
  // The open note is the route's vault's: every vault has an `Inbox.md`.
  const currentVault = route.section === "notes" ? (route.vault ?? vault?.id) : undefined;
  const places = useItemMenu();
  const placeItems = usePlaceItems();
  return (
    <div className="sidebar__notes" ref={container}>
      <FilterChip
        filter={filter}
        onLeave={(first) => {
          focusTreeIn(container.current, first);
        }}
      />
      <DailyNoteRow onNavigate={onNavigate} />
      <BookmarksSection route={route} onNavigate={onNavigate} />
      <RecentNotes route={route} filter={filter.text} onNavigate={onNavigate} />
      {/* The vault-wide procedures (R-3.6.117). */}
      <SidebarProcedures route={route} onNavigate={onNavigate} />
      {/* The chosen vault's tree only, or every open vault's (R-3.6.149, assumed 2026-12-07). */}
      {(chosen === null ? (vaults ?? []) : [chosen]).map((v) => (
        <NotesTree
          key={v.id}
          vault={v}
          heading={several ? v.name : t("nav.notes")}
          filter={filter}
          label={several ? v.name : t("nav.notes")}
          current={currentVault === v.id ? current : undefined}
          onNavigate={onNavigate}
          followFilter
          revealable
        />
      ))}
      {/* The notes deleted within the retention period, with Restore (R-3.6.115). */}
      <a
        className="nav__item sidebar__deleted"
        href={formatHash({ section: "deleted" })}
        aria-current={route.section === "deleted" ? "page" : undefined}
        onClick={onNavigate}
        {...places.bind(t("context.placeActions", { name: t("deleted.title") }), () => placeItems({ section: "deleted" }, onNavigate))}
      >
        <svg className="nav__icon" viewBox="0 0 24 24" aria-hidden="true">
          <path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6" />
        </svg>
        <span>{t("deleted.title")}</span>
      </a>
      {places.menu}
    </div>
  );
}
