import { lazy, Suspense } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { NotePath, VaultId } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { formatHash, type Route } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { ChangesView } from "../changes/ChangesView";
import { AgentsHelp } from "../agents/AgentsHelp";
import { AgentsView } from "../agents/AgentsView";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { EmptyState } from "../EmptyState";

import { NotesTree } from "../notes/NotesTree";
import { NewProjectButton } from "../notes/SidebarSections";
import { useLoad } from "../useLoad";
import { ConflictsView } from "./ConflictsView";
import { LinkList } from "./LinkList";
import { SettingsView } from "./SettingsView";
import { TaskQueryView } from "./TaskSection";
import { SearchPage } from "../search/SearchPage";
import { go as goTo } from "../go";
import { GLYPHS } from "../format";
import { RowMenu } from "../tasks/RowMenu";
import { filterProjects, shownStatus, useProjectFilter } from "../notes/projectFilter";
import { ProjectFilterToggle, ProjectStatusLabel, ProjectStatusMenu, useProjectMenu } from "../notes/ProjectStatus";
import { isNotePath } from "../attachments/files";

// The editor (CodeMirror) loads only when a note is opened, keeping the first load small.
const NoteEditor = lazy(() => import("../editor/NoteEditor"));
const FilePage = lazy(() => import("../attachments/FilePage"));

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
  conflicts: "conflict.title",
  settings: "settings.title",
  search: "search.title",
  help: "help.agents.title",
};

export function Heading({ title, subtitle }: { readonly title: string; readonly subtitle?: string }) {
  return (
    <header className="section__header">
      <h1 id="section-title" className="section__title">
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

function Editor({ path, line, vaultId }: { readonly path: string; readonly line?: number | undefined; readonly vaultId?: string | undefined }) {
  const t = useT();
  const vault = useRouteVault(vaultId);
  if (vault === null) return vaultId === undefined ? null : <VaultGone />;
  return (
    <Suspense fallback={<p className="section__status">{t("list.loading")}</p>}>
      {/* A file that is not a note opens as its own page (R-3.6.63). */}
      {isNotePath(path) ? (
        <NoteEditor key={`${vault.id}:${path}`} vault={vault} path={path as NotePath} {...(line === undefined ? {} : { line })} />
      ) : (
        <FilePage key={`${vault.id}:${path}`} vault={vault} path={path as NotePath} />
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

function ProjectPage({ projectKey, tab, vaultId }: { readonly projectKey: string; readonly tab: "tasks" | "notes"; readonly vaultId?: string | undefined }) {
  const t = useT();
  const core = useCore();
  const { scope, revision } = useAppState();
  const projects = useLoad(() => core.listProjects(scope), [core, scope, revision]);
  const project =
    projects.status === "ready" ? projects.value.find((p) => p.key === projectKey && (vaultId === undefined || p.vault === vaultId)) : undefined;
  const inVault = vaultId === undefined ? {} : { vault: vaultId };
  // R-3.6.61: the page's "…" offers the project's status actions; a page whose project was closed stays open.
  const menu = useProjectMenu();
  const all = projects.status === "ready" ? projects.value : [];
  return (
    <>
      <header className="section__header section__header--project">
        <h1 id="section-title" className="section__title">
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
      <nav className="tabs" aria-label={t("project.tabs")}>
        <a className="tabs__tab" href={formatHash({ section: "projects", key: projectKey, tab: "tasks", ...inVault })} aria-current={tab === "tasks" ? "page" : undefined}>
          {t("project.tasks")}
        </a>
        <a className="tabs__tab" href={formatHash({ section: "projects", key: projectKey, tab: "notes", ...inVault })} aria-current={tab === "notes" ? "page" : undefined}>
          {t("project.notes")}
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
          emptyTitle="project.emptyTitle"
          emptyBody="project.emptyBody"
        />
      ) : (
        project !== undefined && <ProjectNotes folder={project.folder} vaultId={project.vault} title={project.title} />
      )}
    </>
  );
}

function ViewPage({ path, vaultId }: { readonly path: string; readonly vaultId?: string | undefined }) {
  const t = useT();
  const core = useCore();
  const { revision } = useAppState();
  const vault = useRouteVault(vaultId);
  const note = useLoad(() => (vault === null ? Promise.reject(new Error("no vault")) : core.readNote(vault.id, path as NotePath)), [core, vault, path, revision]);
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
  const core = useCore();
  const { scope, revision } = useAppState();
  const inVault = useInVault();
  const groupOf = useVaultGroup();
  const projects = useLoad(() => (route.section === "projects" ? core.listProjects(scope) : Promise.resolve([])), [core, scope, revision, route.section]);
  // R-3.6.60: the Projects page's own filter, and each project's status menu.
  const [projectFilter, setProjectFilter] = useProjectFilter();
  const projectMenu = useProjectMenu();
  const views = useLoad(() => (route.section === "views" ? core.listViews(scope) : Promise.resolve([])), [core, scope, revision, route.section]);
  const heading = <SectionHeading route={route} />;
  switch (route.section) {
    case "inbox":
    case "today":
    case "upcoming":
      return (
        <section className="section section--wide" aria-labelledby="section-title">
          {heading}
          <TaskQueryView
            query={{ kind: "builtin", view: route.section }}
            label={t(TITLES[route.section])}
            listKey={route.section}
            reschedule={route.section === "upcoming"}
            printable
            emptyTitle={EMPTY[route.section][0]}
            emptyBody={EMPTY[route.section][1]}
          />
        </section>
      );
    case "projects":
      if (route.key !== undefined)
        return (
          <section className="section section--wide" aria-labelledby="section-title">
            <ProjectPage projectKey={route.key} tab={route.tab ?? "tasks"} vaultId={route.vault} />
          </section>
        );
      return (
        <section className="section" aria-labelledby="section-title">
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
            <Editor path={route.path} line={route.line} vaultId={route.vault} />
          </section>
        );
      // The notes are the tree in the sidebar (06 "Notes tree"); this place says so, and on a
      // phone the tree is in the drawer behind the menu button.
      return (
        <section className="section" aria-labelledby="section-title">
          {heading}
          <EmptyState title={t("notes.pickTitle")} body={t("notes.pickBody")} />
        </section>
      );
    case "views":
      if (route.path !== undefined)
        return (
          <section className="section section--wide" aria-labelledby="section-title">
            <ViewPage path={route.path} vaultId={route.vault} />
          </section>
        );
      return (
        <section className="section" aria-labelledby="section-title">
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
        <section className="section" aria-labelledby="section-title">
          {heading}
          <AgentsView />
        </section>
      );
    case "changes":
      return (
        <section className="section" aria-labelledby="section-title">
          {heading}
          {/* A new actor in the address starts the feed filtered to it (R-3.6.83). */}
          <ChangesView key={route.actor ?? ""} {...(route.actor === undefined ? {} : { actor: route.actor })} />
        </section>
      );
    case "conflicts":
      return (
        <section className="section" aria-labelledby="section-title">
          {heading}
          <ConflictsView />
        </section>
      );
    case "settings":
      return (
        <section className="section" aria-labelledby="section-title">
          {heading}
          <SettingsView />
        </section>
      );
    case "help":
      return (
        <section className="section" aria-labelledby="section-title">
          {heading}
          <AgentsHelp />
        </section>
      );
    case "search":
      return (
        <section className="section section--wide" aria-labelledby="section-title">
          <SearchPage q={route.q} onNavigate={goTo} />
        </section>
      );
  }
}
