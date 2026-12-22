// SPDX-License-Identifier: AGPL-3.0-or-later
import { lazy, Suspense, useMemo } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { NotePath, VaultId } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { formatHash, type ProjectTab, type Route } from "../../routing/routes";
import { useAppState, useInVault, useRevision, useScopedRevision } from "../AppState";
import { ChangesView } from "../changes/ChangesView";
import { AgentsHelp } from "../agents/AgentsHelp";
import { AgentsView } from "../agents/AgentsView";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { EmptyState } from "../EmptyState";

import { NotesTree } from "../notes/NotesTree";
import { useBookmarkItem } from "../notes/bookmarks";
import { NewProjectButton } from "../notes/SidebarSections";
import { useLoad } from "../useLoad";
import { ConflictsView } from "./ConflictsView";
import { LinkList } from "./LinkList";
import { SettingsView } from "./SettingsView";
import { TaskQueryView } from "./TaskSection";
import { SearchPage } from "../search/SearchPage";
import { go as goTo } from "../go";
import { RecentlyDeleted } from "../history/RecentlyDeleted";
import { GLYPHS } from "../format";
import { RowMenu } from "../tasks/RowMenu";
import { filterProjects, shownStatus, useProjectFilter } from "../notes/projectFilter";
import { ProjectFilterToggle, ProjectStatusLabel, ProjectStatusMenu, useProjectMenu } from "../notes/ProjectStatus";
import { isNotePath } from "../attachments/files";
import { useAddTasksFromTemplate } from "../notes/templates";
import { ProjectProcedures } from "../notes/procedures";
import { usePane } from "../layout/pane";

// The editor (CodeMirror) loads only when a note is opened, keeping the first load small.
const NoteEditor = lazy(() => import("../editor/NoteEditor"));
const FilePage = lazy(() => import("../attachments/FilePage"));
// Insights load when opened too: the graphs' layout (d3-force) stays out of the first load.
const InsightsPage = lazy(() => import("../insights/InsightsPage"));

const EMPTY: Readonly<Record<"inbox" | "today" | "upcoming", readonly [MessageKey, MessageKey]>> = {
  inbox: ["empty.inbox.title", "empty.inbox.body"],
  today: ["empty.today.title", "empty.today.body"],
  upcoming: ["empty.upcoming.title", "empty.upcoming.body"],
};

/** Each page's title: its heading and the window's title (Shell). */
export const TITLES: Readonly<Record<Route["section"], MessageKey>> = {
  inbox: "nav.inbox",
  today: "nav.today",
  upcoming: "nav.upcoming",
  views: "nav.views",
  projects: "nav.projects",
  agents: "nav.agents",
  notes: "nav.notes",
  changes: "nav.changes",
  insights: "nav.insights",
  conflicts: "conflict.title",
  settings: "settings.title",
  search: "search.title",
  help: "help.agents.title",
  deleted: "deleted.title",
};

export function Heading({ title, subtitle }: { readonly title: string; readonly subtitle?: string }) {
  // Each pane's page heading has its own id (R-3.6.107).
  const headingId = usePane().headingId;
  return (
    <header className="section__header">
      <h1 id={headingId} className="section__title">
        {title}
      </h1>
      {subtitle !== undefined && <p className="section__subtitle">{subtitle}</p>}
    </header>
  );
}

/** The section's own heading (Today also shows the date, formatted with Intl). */
export function SectionHeading({ route }: { readonly route: Route }) {
  const t = useT();
  const intl = useIntl();
  return (
    <Heading
      title={t(TITLES[route.section])}
      {...(route.section === "today" ? { subtitle: intl.formatDate(new Date(), { weekday: "long", day: "numeric", month: "long" }) } : {})}
    />
  );
}

/** The open vault a route names (`vault`), or the one new things go to when it names none. */
function useRouteVault(id: string | undefined) {
  const { vault, vaults } = useAppState();
  if (id === undefined) return vault;
  return vaults?.find((v) => v.id === id) ?? null;
}

/** With several vaults open, the heading a project or view is listed under: its vault's name (06
 * "Information architecture": projects grouped by vault). With one, none. */
function useVaultGroup(): (id: string) => { readonly group?: { readonly key: string; readonly name: string } } {
  const { vaults } = useAppState();
  const several = (vaults?.length ?? 0) > 1;
  return (id) => (several ? { group: { key: id, name: vaults?.find((v) => v.id === id)?.name ?? id } } : {});
}

function VaultGone() {
  return <CoreErrorMessage error="notFound" />;
}

function Editor({ path, line, page, vaultId }: { readonly path: string; readonly line?: number | undefined; readonly page?: number | undefined; readonly vaultId?: string | undefined }) {
  const t = useT();
  const vault = useRouteVault(vaultId);
  if (vault === null) return vaultId === undefined ? null : <VaultGone />;
  return (
    <Suspense fallback={<p className="section__status">{t("list.loading")}</p>}>
      {/* A file that is not a note opens as its own page (R-3.6.63). */}
      {isNotePath(path) ? (
        <NoteEditor key={`${vault.id}:${path}`} vault={vault} path={path as NotePath} {...(line === undefined ? {} : { line })} />
      ) : (
        <FilePage key={`${vault.id}:${path}`} vault={vault} path={path as NotePath} page={page} />
      )}
    </Suspense>
  );
}

/** A project page's Notes tab (06 "Projects"): the tree of the project's folder. */
function ProjectNotes({ folder, vaultId, title }: { readonly folder: string; readonly vaultId: string; readonly title: string }) {
  const vault = useRouteVault(vaultId);
  if (vault === null) return <VaultGone />;
  return <NotesTree vault={vault} root={folder} label={title} />;
}

function ProjectPage({ projectKey, tab, vaultId }: { readonly projectKey: string; readonly tab: ProjectTab; readonly vaultId?: string | undefined }) {
  const t = useT();
  const headingId = usePane().headingId;
  const core = useCore();
  const { scope } = useAppState();
  const projectsRev = useRevision("projects");
  const projects = useLoad(() => core.listProjects(scope), [core, scope, projectsRev]);
  const project =
    projects.status === "ready" ? projects.value.find((p) => p.key === projectKey && (vaultId === undefined || p.vault === vaultId)) : undefined;
  const inVault = vaultId === undefined ? {} : { vault: vaultId };
  // R-3.6.61: the page's "…" offers the project's status actions; a page whose project was closed stays open.
  const menu = useProjectMenu();
  const all = projects.status === "ready" ? projects.value : [];
  // "Add tasks from template…" in the list's "…" (R-3.6.104): to the project, in its vault.
  const fromTemplate = useAddTasksFromTemplate(project?.vault ?? null, project === undefined ? null : { kind: "project", key: project.key, section: null });
  return (
    <>
      <header className="section__header section__header--project">
        <h1 id={headingId} className="section__title">
          {project?.title ?? projectKey}
        </h1>
        {project !== undefined && <ProjectStatusLabel status={shownStatus(project, all)} />}
        {project !== undefined && (
          <RowMenu label={t("project.menu", { title: project.title })} items={menu.items(project, all)} className="section__more" tabbable>
            <span aria-hidden="true">{GLYPHS.more}</span>
          </RowMenu>
        )}
      </header>
      {menu.dialog}
      {fromTemplate.dialog}
      <nav className="tabs" aria-label={t("project.tabs")}>
        <a className="tabs__tab" href={formatHash({ section: "projects", key: projectKey, tab: "tasks", ...inVault })} aria-current={tab === "tasks" ? "page" : undefined}>
          {t("project.tasks")}
        </a>
        <a className="tabs__tab" href={formatHash({ section: "projects", key: projectKey, tab: "notes", ...inVault })} aria-current={tab === "notes" ? "page" : undefined}>
          {t("project.notes")}
        </a>
        {/* The project's procedures, then the vault's (R-3.6.117, §Q4 (a)). */}
        <a className="tabs__tab" href={formatHash({ section: "projects", key: projectKey, tab: "procedures", ...inVault })} aria-current={tab === "procedures" ? "page" : undefined}>
          {t("procedure.list")}
        </a>
      </nav>
      {tab === "tasks" ? (
        <TaskQueryView
          query={{ kind: "project", key: projectKey }}
          // The route names the vault: only its project's tasks, not a same-key project's elsewhere.
          scope={vaultId === undefined ? undefined : { kind: "vault", vault: vaultId as VaultId }}
          label={project?.title ?? projectKey}
          listKey={`project:${vaultId ?? ""}:${projectKey}`}
          printable
          menuItems={fromTemplate.item === null ? [] : [fromTemplate.item]}
          emptyTitle="project.emptyTitle"
          emptyBody="project.emptyBody"
        />
      ) : tab === "notes" ? (
        project !== undefined && <ProjectNotes folder={project.folder} vaultId={project.vault} title={project.title} />
      ) : (
        project !== undefined && <ProjectProcedures project={project} />
      )}
    </>
  );
}

function ViewPage({ path, vaultId }: { readonly path: string; readonly vaultId?: string | undefined }) {
  const t = useT();
  const core = useCore();
  const appState = useAppState();
  const vault = useRouteVault(vaultId);
  const noteRev = useRevision("notes", "files");
  const note = useLoad(() => (vault === null ? Promise.reject(new Error("no vault")) : core.readNote(vault.id, path as NotePath)), [core, vault, path, noteRev]);
  // "Bookmark" / "Remove bookmark" in the view's "…" (R-3.6.105).
  const bookmarkTarget = useMemo(() => ({ kind: "note" as const, path: path as NotePath }), [path]);
  const bookmark = useBookmarkItem(appState, vault?.id ?? null, bookmarkTarget);
  if (vault === null && vaultId !== undefined) return <VaultGone />;
  if (note.status === "loading") return <p className="section__status">{t("list.loading")}</p>;
  if (note.status === "error")
    return (
      <CoreErrorMessage error={note.error} />
    );
  const query = note.value.parsed.query_blocks[0];
  return (
    <>
      <Heading title={note.value.parsed.title} />
      <p className="section__subtitle">
        <a href={formatHash({ section: "notes", path, ...(vaultId === undefined ? {} : { vault: vaultId }) })}>{t("view.edit")}</a>
      </p>
      {query === undefined ? (
        <p className="section__status">{t("view.noQuery")}</p>
      ) : (
        <TaskQueryView
          query={{ kind: "query", text: query.query }}
          // A view runs over the vault it is stored in, as a project page does (06 "Task views").
          scope={vault === null ? undefined : { kind: "vault", vault: vault.id }}
          label={note.value.parsed.title}
          listKey={`view:${vault?.id ?? ""}:${path}`}
          printable
          menuItems={bookmark === null ? [] : [bookmark]}
          emptyTitle="view.emptyTitle"
          emptyBody="view.emptyBody"
        />
      )}
    </>
  );
}

/** The main area for a route, once a vault is open. */
export function Main({ route }: { readonly route: Route }) {
  const t = useT();
  const headingId = usePane().headingId;
  const core = useCore();
  // The vault chosen in the vault menu, or every open vault (R-3.6.149, assumed 2026-12-07).
  const { shown, target } = useAppState();
  const inVault = useInVault();
  const groupOf = useVaultGroup();
  // "Add tasks from template…" in the Inbox's "…" (R-3.6.104): to the inbox of the vault new tasks go
  // to, the chosen one while one is (R-3.6.149), else the first.
  const inboxTemplate = useAddTasksFromTemplate(route.section === "inbox" ? (target?.id ?? null) : null, { kind: "inbox" });
  // Each row names its open tasks, which a tick in any of the project's notes changes.
  const projectsRev = useScopedRevision(shown, "projects", "notes");
  const projects = useLoad(() => (route.section === "projects" ? core.listProjects(shown) : Promise.resolve([])), [core, shown, projectsRev, route.section]);
  // R-3.6.60: the Projects page's own filter, and each project's status menu.
  const [projectFilter, setProjectFilter] = useProjectFilter();
  const projectMenu = useProjectMenu();
  const viewsRev = useScopedRevision(shown, "notes", "files");
  const views = useLoad(() => (route.section === "views" ? core.listViews(shown) : Promise.resolve([])), [core, shown, viewsRev, route.section]);
  const heading = <SectionHeading route={route} />;
  switch (route.section) {
    case "inbox":
    case "today":
    case "upcoming":
      return (
        <section className="section section--wide" aria-labelledby={headingId}>
          {heading}
          <TaskQueryView
            query={{ kind: "builtin", view: route.section }}
            scope={shown}
            label={t(TITLES[route.section])}
            listKey={route.section}
            reschedule={route.section === "upcoming"}
            printable
            menuItems={inboxTemplate.item === null ? [] : [inboxTemplate.item]}
            emptyTitle={EMPTY[route.section][0]}
            emptyBody={EMPTY[route.section][1]}
          />
          {inboxTemplate.dialog}
        </section>
      );
    case "projects":
      if (route.key !== undefined)
        return (
          <section className="section section--wide" aria-labelledby={headingId}>
            <ProjectPage projectKey={route.key} tab={route.tab ?? "tasks"} vaultId={route.vault} />
          </section>
        );
      return (
        <section className="section" aria-labelledby={headingId}>
          {heading}
          {/* An action above the list, so it never reads as one of the projects (R-3.6.43). */}
          <p className="section__actions section__actions--top">
            <NewProjectButton />
          </p>
          {projects.status === "ready" && projects.value.length > 0 && <ProjectFilterToggle value={projectFilter} onChange={setProjectFilter} />}
          <LinkList
            load={
              projects.status === "ready"
                ? {
                    status: "ready",
                    // Each project's status is named by its status menu (R-3.6.60).
                    value: filterProjects(projects.value, projectFilter).map((p) => ({
                      key: `${p.vault}:${p.key}`,
                      href: formatHash({ section: "projects", key: p.key, ...inVault(p.vault) }),
                      title: p.title,
                      detail: t("project.openTasks", { count: p.open_tasks }),
                      action: <ProjectStatusMenu project={p} all={projects.value} menu={projectMenu} />,
                      ...groupOf(p.vault),
                    })),
                  }
                : projects
            }
            // No project at all, or none the filter shows (R-3.6.60).
            emptyTitle={projects.status === "ready" && projects.value.length > 0 ? t("projects.filterEmpty", { filter: projectFilter }) : t("empty.projects.title")}
            emptyBody={projects.status === "ready" && projects.value.length > 0 ? t("projects.filterEmptyBody") : t("empty.projects.body")}
          />
          {projectMenu.dialog}
        </section>
      );
    case "notes":
      if (route.path !== undefined)
        return (
          <section className="section section--wide" aria-label={route.path}>
            <Editor path={route.path} line={route.line} page={route.page} vaultId={route.vault} />
          </section>
        );
      // The notes are the tree in the sidebar (06 "Notes tree"); this place says so, and on a
      // phone the tree is in the drawer the bottom bar's Notes opens (R-3.6.171).
      return (
        <section className="section" aria-labelledby={headingId}>
          {heading}
          <EmptyState title={t("notes.pickTitle")} body={t("notes.pickBody")} />
        </section>
      );
    case "views":
      if (route.path !== undefined)
        return (
          <section className="section section--wide" aria-labelledby={headingId}>
            <ViewPage path={route.path} vaultId={route.vault} />
          </section>
        );
      return (
        <section className="section" aria-labelledby={headingId}>
          {heading}
          <LinkList
            load={
              views.status === "ready"
                ? { status: "ready", value: views.value.map((v) => ({ key: `${v.vault}:${v.path}`, href: formatHash({ section: "views", path: v.path, ...inVault(v.vault) }), title: v.title, ...groupOf(v.vault) })) }
                : views
            }
            emptyTitle={t("empty.views.title")}
            emptyBody={t("empty.views.body")}
          />
        </section>
      );
    case "agents":
      return (
        <section className="section" aria-labelledby={headingId}>
          {heading}
          <AgentsView />
        </section>
      );
    case "changes":
      return (
        <section className="section" aria-labelledby={headingId}>
          {heading}
          {/* A new actor in the address starts the feed filtered to it (R-3.6.83). */}
          <ChangesView key={route.actor ?? ""} {...(route.actor === undefined ? {} : { actor: route.actor })} />
        </section>
      );
    case "insights":
      return (
        <section className="section section--wide" aria-labelledby={headingId}>
          {heading}
          <Suspense fallback={<p className="section__status">{t("list.loading")}</p>}>
            <InsightsPage tab={route.tab ?? "graph"} />
          </Suspense>
        </section>
      );
    case "conflicts":
      return (
        <section className="section" aria-labelledby={headingId}>
          {heading}
          <ConflictsView />
        </section>
      );
    case "settings":
      return (
        <section className="section" aria-labelledby={headingId}>
          {heading}
          <SettingsView />
        </section>
      );
    case "deleted":
      return (
        <section className="section" aria-labelledby={headingId}>
          {heading}
          <RecentlyDeleted />
        </section>
      );
    case "help":
      return (
        <section className="section" aria-labelledby={headingId}>
          {heading}
          <AgentsHelp />
        </section>
      );
    case "search":
      return (
        <section className="section section--wide" aria-labelledby={headingId}>
          <SearchPage q={route.q} onNavigate={goTo} />
        </section>
      );
  }
}
