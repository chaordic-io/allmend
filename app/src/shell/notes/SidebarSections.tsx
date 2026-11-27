// The sidebar's sections (06 "Information architecture"): Projects in the Tasks tab, with its "+"
// and the project folders, and the Notes tab: a filter, the recent notes and the notes tree of
// each open vault (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
import { useId, useMemo, useState, type ReactNode } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { NotePath, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatHash, type Route } from "../../routing/routes";
import { AddButton } from "../AddButton";
import { useAppState, useInVault } from "../AppState";
import { matchesWords } from "../commands";
import { ERROR_MESSAGES } from "../errors";
import { go } from "../go";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";
import { NameDialog } from "./NotesDialogs";
import { NotesTree } from "./NotesTree";
import { createProject } from "./projects";
import { useRecentNotes } from "./recent";

/** "New project": asks for a name, has the core make the folder, and opens the project. In the
 * sidebar it is the "+" beside Projects (`add`), on the Projects page a button with its name. */
export function NewProjectButton({ onNavigate, add = false }: { readonly onNavigate?: () => void; readonly add?: boolean }) {
  const t = useT();
  const core = useCore();
  const toast = useToast();
  const inVault = useInVault();
  const { vault, bump } = useAppState();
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
        <NameDialog
          title={t("project.new")}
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

export function SidebarProjects({ route, onNavigate, icon }: { readonly route: Route; readonly onNavigate: () => void; readonly icon: ReactNode }) {
  const t = useT();
  const core = useCore();
  const inVault = useInVault();
  const { scope, revision, vault } = useAppState();
  const projects = useLoad(() => core.listProjects(scope), [core, scope, revision]);
  const current = route.section === "projects" ? route.key : undefined;
  // The open project is the route's vault's: another vault's project of that key is not it.
  const currentVault = route.section === "projects" ? (route.vault ?? vault?.id) : undefined;
  return (
    <>
      <div className="nav__row">
        <a className="nav__item" href={formatHash({ section: "projects" })} aria-current={route.section === "projects" ? "page" : undefined} onClick={onNavigate}>
          {icon}
          <span>{t("nav.projects")}</span>
        </a>
        <NewProjectButton onNavigate={onNavigate} add />
      </div>
      {projects.status === "ready" && projects.value.length > 0 && (
        <ul className="nav__subitems nav__sub" aria-label={t("nav.projects")}>
          {projects.value.map((p) => (
            <li key={`${p.vault}:${p.key}`}>
              <a
                className="nav__subitem"
                href={formatHash({ section: "projects", key: p.key, ...inVault(p.vault) })}
                aria-current={current === p.key && currentVault === p.vault ? "page" : undefined}
                onClick={onNavigate}
              >
                {p.title}
              </a>
            </li>
          ))}
        </ul>
      )}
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
  const { scope, revision, vault } = useAppState();
  const recent = useRecentNotes();
  const headingId = useId();
  const inScope = useMemo(() => recent.filter((n) => scope.kind === "all" || n.vault === scope.vault), [recent, scope]);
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
    [core, inScope, revision],
  );
  const titles = useMemo(() => new Map((notes.status === "ready" ? notes.value : []).filter((e) => e !== null)), [notes]);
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
            >
              {n.title}
            </a>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** The Notes tab (R-3.6.1): one filter over everything below it, the recent notes, then the notes
 * tree of each open vault with its "+" (under the vault's name when several are open). */
export function SidebarNotes({ route, onNavigate }: { readonly route: Route; readonly onNavigate: () => void }) {
  const t = useT();
  const { vaults, vault } = useAppState();
  const [filter, setFilter] = useState("");
  const several = (vaults?.length ?? 0) > 1;
  const current = route.section === "notes" ? route.path : undefined;
  // The open note is the route's vault's: every vault has an `Inbox.md`.
  const currentVault = route.section === "notes" ? (route.vault ?? vault?.id) : undefined;
  return (
    <div className="sidebar__notes">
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
      <RecentNotes route={route} filter={filter} onNavigate={onNavigate} />
      {(vaults ?? []).map((v) => (
        <NotesTree
          key={v.id}
          vault={v}
          heading={several ? v.name : t("nav.notes")}
          filter={filter}
          label={several ? v.name : t("nav.notes")}
          current={currentVault === v.id ? current : undefined}
          onNavigate={onNavigate}
        />
      ))}
    </div>
  );
}
