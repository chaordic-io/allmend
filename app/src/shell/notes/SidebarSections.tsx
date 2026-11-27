// What the sidebar shows below Projects and Notes (06 "Information architecture"): the project
// folders with "+ New project", and the notes tree of each open vault.
import { useState } from "react";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import { useT } from "../../i18n/useT";
import { formatHash, type Route } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { ERROR_MESSAGES } from "../errors";
import { go } from "../go";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";
import { NameDialog } from "./NotesDialogs";
import { NotesTree } from "./NotesTree";
import { createProject } from "./projects";


/** "+ New project": asks for a name, has the core make the folder, and opens the project. */
export function NewProjectButton({ onNavigate, className }: { readonly onNavigate?: () => void; readonly className?: string }) {
  const t = useT();
  const core = useCore();
  const toast = useToast();
  const inVault = useInVault();
  const { vault, bump } = useAppState();
  const [asking, setAsking] = useState(false);
  if (vault === null) return null;
  return (
    <>
      <button
        type="button"
        className={className ?? "button"}
        onClick={() => {
          setAsking(true);
        }}
      >
        {t("project.new")}
      </button>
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

export function SidebarProjects({ route, onNavigate }: { readonly route: Route; readonly onNavigate: () => void }) {
  const t = useT();
  const core = useCore();
  const inVault = useInVault();
  const { scope, revision, vault } = useAppState();
  const projects = useLoad(() => core.listProjects(scope), [core, scope, revision]);
  const current = route.section === "projects" ? route.key : undefined;
  // The open project is the route's vault's: another vault's project of that key is not it.
  const currentVault = route.section === "projects" ? (route.vault ?? vault?.id) : undefined;
  return (
    <div className="nav__sub">
      {projects.status === "ready" && projects.value.length > 0 && (
        <ul className="nav__subitems" aria-label={t("nav.projects")}>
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
      <NewProjectButton onNavigate={onNavigate} className="nav__subaction" />
    </div>
  );
}

export function SidebarNotes({ route, onNavigate }: { readonly route: Route; readonly onNavigate: () => void }) {
  const t = useT();
  const { vaults, vault } = useAppState();
  const several = (vaults?.length ?? 0) > 1;
  const current = route.section === "notes" ? route.path : undefined;
  // The open note is the route's vault's: every vault has an `Inbox.md`.
  const currentVault = route.section === "notes" ? (route.vault ?? vault?.id) : undefined;
  return (
    <div className="nav__sub">
      {(vaults ?? []).map((v) => (
        <div key={v.id}>
          {several && <p className="nav__vault">{v.name}</p>}
          <NotesTree vault={v} label={several ? v.name : t("nav.notes")} current={currentVault === v.id ? current : undefined} onNavigate={onNavigate} />
        </div>
      ))}
    </div>
  );
}
