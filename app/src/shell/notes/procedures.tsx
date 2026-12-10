// SPDX-License-Identifier: AGPL-3.0-or-later
// Procedures in the app (R-3.6.117 to R-3.6.119; docs/proposals/procedures.md steps 4 and 5,
// docs/proposals/procedure-guidance.md steps 1 and 2): the
// vault's procedures in the Notes tab and on a project's Procedures tab (a project's own first,
// then the vault-wide ones, §Q4 (a)), "Mark as procedure" / "Unmark as procedure" where a note's
// "…" is, "New procedure" (the core writes a worked example, R-3.1.90), "Start procedure" with one
// field per input, and where there are none, a brief of what a procedure is. The core lists the
// procedures, starts a run and writes every change (R-3.10.43, R-3.10.44); the UI never reads a
// procedure's text itself.
import { useCallback, useId, useMemo, useState, type ReactNode } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { ApplyResult, NotePath, ProcedureSummary, ProjectSummary, RunPreviewRequest, TaskTarget, VaultId } from "../../core/types";
import { useList, useT } from "../../i18n/useT";
import { formatHash, type Route } from "../../routing/routes";
import { AddButton } from "../AddButton";
import { useAppState, useInVault } from "../AppState";
import { Dialog } from "../Dialog";
import { saveOpenEditor } from "../editor/openEditor";
import { errorReason } from "../errors";
import { GLYPHS } from "../format";
import { go } from "../go";
import type { MenuItem } from "../Menu";
import { RowMenu } from "../tasks/RowMenu";
import { useUndoToast } from "../tasks/useTaskActions";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";
import { NameDialog } from "./NotesDialogs";
import { pickableProjects } from "./projectFilter";
import { RunPreviewRegion, useRunPreview } from "./RunPreview";
import { NotePicker, type PickerSource } from "./templates";

/** The folder "New procedure" makes a procedure in (R-3.6.119): `procedures/` in the vault's top level or in a project's folder. */
export const PROCEDURES_FOLDER = "procedures";

/** Where "New procedure" puts it: `procedures` under `folder` ("" the vault's top level). */
export const proceduresFolderIn = (folder: string) => (folder === "" ? PROCEDURES_FOLDER : `${folder}/${PROCEDURES_FOLDER}`);

/** Where a run goes, as the start dialog's "Add to" names it: the Inbox or a project by its key. */
export type RunPlace = { readonly kind: "inbox" } | { readonly kind: "project"; readonly key: string };

/**
 * Where a run goes unless the person picks another place (§Q2 (a), R-3.6.118): started on a
 * project's page, that project; else the procedure's own project; else the Inbox.
 */
export function defaultPlace(procedure: Pick<ProcedureSummary, "project">, project: string | null): RunPlace {
  const key = project ?? procedure.project;
  return key === null ? { kind: "inbox" } : { kind: "project", key };
}

/** The op's target for a place. */
export const targetOf = (place: RunPlace): TaskTarget => (place.kind === "inbox" ? { kind: "inbox" } : { kind: "project", key: place.key, section: null });

/** The `<select>` value of a place, and back. */
const placeValue = (place: RunPlace) => (place.kind === "inbox" ? "inbox" : `project:${place.key}`);
const placeOf = (value: string): RunPlace => (value.startsWith("project:") ? { kind: "project", key: value.slice("project:".length) } : { kind: "inbox" });

/** Only the values typed: an input left empty is not sent, so the run keeps its `{{name}}` (R-3.1.78). */
export function givenInputs(values: Readonly<Record<string, string>>): Record<string, string> {
  return Object.fromEntries(Object.entries(values).filter(([, v]) => v.trim() !== ""));
}

/** The field a refusal is about (R-3.10.44): the input it names, "" for the values together, null for none. */
export function refusedInput(error: CoreError): string | null {
  return error.refusal?.kind === "invalidInput" ? error.refusal.input : null;
}

/** The vault's procedures by path (every one, wherever it is), for the menus that offer Mark, Unmark and Start. */
export function useProcedures(vault: VaultId | null): ReadonlyMap<string, ProcedureSummary> {
  const core = useCore();
  const { revision } = useAppState();
  const loaded = useLoad(() => (vault === null ? Promise.resolve([]) : core.procedures(vault)), [core, vault, revision]);
  return useMemo(() => (loaded.status === "ready" ? new Map(loaded.value.map((p) => [p.path, p])) : new Map<string, ProcedureSummary>()), [loaded]);
}

/**
 * "Start procedure" (R-3.6.118): one field per input, in the procedure's order, and where the run
 * goes, then a preview of the run as the core would write it (R-3.10.54), following the fields. A
 * value the core refuses, on Start or in the preview, is marked on its field with why until it is
 * changed; anything else is said above the buttons. Escape or Cancel starts nothing.
 */
export function StartProcedureDialog({
  procedure,
  project,
  onStarted,
  onClose,
}: {
  readonly procedure: ProcedureSummary;
  /** The project whose page it was started on, by key; null elsewhere. */
  readonly project: string | null;
  readonly onStarted: (result: ApplyResult, place: RunPlace) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const list = useList();
  const core = useCore();
  const { bump } = useAppState();
  const titleId = useId();
  const introId = useId();
  const fieldId = useId();
  const [values, setValues] = useState<Readonly<Record<string, string>>>({});
  const [place, setPlace] = useState<RunPlace>(() => defaultPlace(procedure, project));
  const [error, setError] = useState<CoreError | null>(null);
  const [busy, setBusy] = useState(false);
  const projects = useLoad(() => core.listProjects({ kind: "vault", vault: procedure.vault }), [core, procedure.vault]);
  const known: readonly ProjectSummary[] = projects.status === "ready" ? projects.value : [];
  // Active projects, and the one chosen even when it is not (a paused project's page).
  const places = known.filter((p) => pickableProjects([p]).length > 0 || (place.kind === "project" && p.key === place.key));
  const request: RunPreviewRequest = useMemo(() => ({ procedure: procedure.path, inputs: givenInputs(values), target: targetOf(place) }), [procedure.path, values, place]);
  const previewed = useRunPreview(procedure.vault, request);
  // The preview's refusal marks a field as Start's does, until that field changes (`dismissed`).
  const [dismissed, setDismissed] = useState<CoreError | null>(null);
  const previewRefusal = previewed.error !== null && previewed.error !== dismissed && refusedInput(previewed.error) !== null ? previewed.error : null;
  const shown = error ?? previewRefusal;
  const refused = shown === null ? null : refusedInput(shown);
  const placeName = (target: TaskTarget) =>
    target.kind === "inbox" ? t("nav.inbox") : target.kind === "project" ? (known.find((p) => p.key === target.key)?.title ?? target.key) : target.path;
  const idOf = (i: number) => `${fieldId}-${String(i)}`;

  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      const result = await core.applyOps(procedure.vault, [{ kind: "start_procedure", procedure: procedure.path, inputs: givenInputs(values), target: targetOf(place) }]);
      bump();
      onStarted(result, place);
    } catch (raw: unknown) {
      setError(toCoreError(raw));
      setBusy(false);
    }
  };

  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="dialog--procedure">
      <form
        aria-describedby={introId}
        onSubmit={(event) => {
          event.preventDefault();
          if (!busy) void submit();
        }}
      >
        <h2 id={titleId} className="dialog__title">
          {t("procedure.startTitle", { title: procedure.title })}
        </h2>
        <div className="procedure__body">
          <p id={introId} className="dialog__note">
            {procedure.inputs.length === 0 ? t("procedure.noInputs") : t("procedure.inputsHint")}
          </p>
          {procedure.inputs.map((name, i) => {
            const wrong = refused === name;
            return (
              <div key={name} className="procedure__field">
                <label htmlFor={idOf(i)} className="procedure__label">
                  {name}
                </label>
                <input
                  id={idOf(i)}
                  className="capture__input procedure__input"
                  type="text"
                  autoComplete="off"
                  value={values[name] ?? ""}
                  aria-invalid={wrong ? true : undefined}
                  aria-describedby={wrong ? `${idOf(i)}-error` : undefined}
                  onChange={(event) => {
                    setValues((v) => ({ ...v, [name]: event.target.value }));
                    if (wrong) {
                      setError(null);
                      setDismissed(previewed.error);
                    }
                  }}
                />
                {wrong && (
                  <p id={`${idOf(i)}-error`} className="procedure__error" role="alert">
                    {t("procedure.inputRefused")}
                  </p>
                )}
              </div>
            );
          })}
          <div className="procedure__field">
            <label htmlFor={`${fieldId}-place`} className="procedure__label">
              {t("procedure.where")}
            </label>
            <select
              id={`${fieldId}-place`}
              className="procedure__select"
              value={placeValue(place)}
              onChange={(event) => {
                setPlace(placeOf(event.target.value));
              }}
            >
              <option value="inbox">{t("nav.inbox")}</option>
              {/* The chosen project shows by its key until the projects are loaded (or when they can't be), so the field never reads Inbox while the run would go to a project. */}
              {place.kind === "project" && !places.some((p) => p.key === place.key) && <option value={placeValue(place)}>{place.key}</option>}
              {places.map((p) => (
                <option key={p.key} value={placeValue({ kind: "project", key: p.key })}>
                  {p.title}
                </option>
              ))}
            </select>
          </div>
          <RunPreviewRegion state={previewed} place={previewed.preview === null ? "" : placeName(previewed.preview.target)} />
        </div>
        {shown !== null && (refused === null || refused === "") && (
          <p className="procedure__error" role="alert">
            {refused === "" ? t("procedure.inputsRefused") : t("procedure.startFailed", { title: procedure.title, reason: errorReason(t, list, shown) })}
          </p>
        )}
        <div className="dialog__actions">
          <button type="button" className="button" onClick={onClose}>
            {t("capture.cancel")}
          </button>
          <button type="submit" className="button button--primary" disabled={busy}>
            {t("procedure.startButton")}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

/** What follows a start (R-3.6.118): a toast with Undo, and the place the run went opens. */
function useRunStarted(): (procedure: ProcedureSummary, result: ApplyResult, place: RunPlace) => void {
  const t = useT();
  const inVault = useInVault();
  const undoToast = useUndoToast();
  return useCallback(
    (procedure, result, place) => {
      undoToast(procedure.vault, result, t("procedure.started", { title: procedure.title }));
      go(formatHash(place.kind === "inbox" ? { section: "inbox" } : { section: "projects", key: place.key, ...inVault(procedure.vault) }));
    },
    [undoToast, t, inVault],
  );
}

/** "Start procedure": `start(procedure, project)` opens the dialog (R-3.6.118). */
export function useStartProcedure(): { readonly start: (procedure: ProcedureSummary, project: string | null) => void; readonly dialog: ReactNode } {
  const started = useRunStarted();
  const [asking, setAsking] = useState<{ readonly procedure: ProcedureSummary; readonly project: string | null } | null>(null);
  const start = useCallback((procedure: ProcedureSummary, project: string | null) => {
    setAsking({ procedure, project });
  }, []);
  const dialog =
    asking === null ? null : (
      <StartProcedureDialog
        procedure={asking.procedure}
        project={asking.project}
        onClose={() => {
          setAsking(null);
        }}
        onStarted={(result, place) => {
          setAsking(null);
          started(asking.procedure, result, place);
        }}
      />
    );
  return { start, dialog };
}

/**
 * Makes a procedure (R-3.6.119, R-3.1.90): one `create_procedure` writes the note in
 * `procedures/` under `folder`, holding the worked example in the app's language and marked, in one
 * change; then it opens, and the toast's Undo takes it back.
 */
function useMakeProcedure(): (vault: VaultId, folder: string, name: string) => Promise<void> {
  const t = useT();
  const list = useList();
  const intl = useIntl();
  const core = useCore();
  const toast = useToast();
  const inVault = useInVault();
  const undoToast = useUndoToast();
  const { bump } = useAppState();
  return useCallback(
    async (vault: VaultId, folder: string, name: string) => {
      let made: ApplyResult;
      try {
        made = await core.applyOps(vault, [{ kind: "create_procedure", folder: proceduresFolderIn(folder), name, locale: intl.locale }]);
      } catch (raw: unknown) {
        bump();
        toast({ text: t("notes.failed", { name, reason: errorReason(t, list, toCoreError(raw)) }) });
        return;
      }
      bump();
      const path = made.created;
      undoToast(vault, made, t("procedure.created", { name }));
      if (path !== null) go(formatHash({ section: "notes", path, ...inVault(vault) }));
    },
    [core, bump, toast, undoToast, inVault, t, list, intl.locale],
  );
}

/**
 * The brief shown where there are no procedures yet (R-3.6.117, R-3.6.118; idea 1 of
 * docs/proposals/procedure-guidance.md): what a procedure is, "New procedure", and how any note
 * becomes one. `heading` is the heading's level where it stands.
 */
export function ProceduresIntro({ heading: Heading, onNew }: { readonly heading: "h2" | "h3"; readonly onNew: () => void }) {
  const t = useT();
  const titleId = useId();
  return (
    <section className="procedures-intro" aria-labelledby={titleId}>
      <Heading id={titleId} className="procedures-intro__title">
        {t("procedure.introTitle")}
      </Heading>
      <p className="procedures-intro__text">{t("procedure.introText")}</p>
      <button type="button" className="button button--primary" onClick={onNew}>
        {t("procedure.new")}
      </button>
      <p className="procedures-intro__text procedures-intro__mark">{t("procedure.introMark")}</p>
    </section>
  );
}

/** "New procedure" (R-3.6.119): `open(vault, folder)` asks for a name, then makes it. */
export function useNewProcedure(): { readonly open: (vault: VaultId, folder: string) => void; readonly dialog: ReactNode } {
  const t = useT();
  const make = useMakeProcedure();
  const [asking, setAsking] = useState<{ readonly vault: VaultId; readonly folder: string } | null>(null);
  const open = useCallback((vault: VaultId, folder: string) => {
    setAsking({ vault, folder });
  }, []);
  const dialog =
    asking === null ? null : (
      <NameDialog
        title={t("procedure.newTitle")}
        onClose={() => {
          setAsking(null);
        }}
        onSave={(name) => {
          const { vault, folder } = asking;
          setAsking(null);
          void make(vault, folder, name);
        }}
      />
    );
  return { open, dialog };
}

/**
 * The lines a note's "…" gains (R-3.6.117): "Mark as procedure", or for a procedure "Start
 * procedure…" and "Unmark as procedure". Marking saves the note's open editor first, so its
 * unsaved text is never lost under the core's write (E13); the toast has Undo. The side panel's
 * "Start procedure…" saves it first too, and starts the procedure as saved then.
 */
export function useProcedureItems(vault: VaultId | null): {
  readonly items: (path: NotePath, name: string) => MenuItem[];
  /** "Start procedure…" for the note at `path` (R-3.6.165's button), null while the core doesn't list it as a procedure. */
  readonly start: (path: NotePath) => (() => void) | null;
  readonly dialog: ReactNode;
} {
  const t = useT();
  const list = useList();
  const core = useCore();
  const toast = useToast();
  const undoToast = useUndoToast();
  const { bump } = useAppState();
  const procedures = useProcedures(vault);
  const starting = useStartProcedure();
  const mark = useCallback(
    async (into: VaultId, path: NotePath, name: string, on: boolean) => {
      const unsaved = await saveOpenEditor(into, path);
      if (unsaved !== null) {
        toast({ text: t("notes.failed", { name, reason: errorReason(t, list, unsaved) }) });
        return;
      }
      try {
        const result = await core.applyOps(into, [on ? { kind: "mark_procedure", note: path } : { kind: "unmark_procedure", note: path }]);
        bump();
        undoToast(into, result, t(on ? "procedure.marked" : "procedure.unmarked", { name }));
      } catch (raw: unknown) {
        toast({ text: t("notes.failed", { name, reason: errorReason(t, list, toCoreError(raw)) }) });
      }
    },
    [core, bump, toast, undoToast, t, list],
  );
  const items = (path: NotePath, name: string): MenuItem[] => {
    if (vault === null) return [];
    const procedure = procedures.get(path);
    if (procedure === undefined) {
      return [{ key: "markProcedure", label: t("procedure.mark"), onSelect: () => void mark(vault, path, name, true) }];
    }
    return [
      {
        key: "startProcedure",
        label: t("procedure.start"),
        onSelect: () => {
          starting.start(procedure, null);
        },
      },
      { key: "unmarkProcedure", label: t("procedure.unmark"), onSelect: () => void mark(vault, path, name, false) },
    ];
  };
  // The panel's button sits beside the editor whose text its problems are of: the editor is saved
  // first and the procedure read again, so the dialog asks for the inputs just written and the run
  // is built from that text, not the one saved before it (E13).
  const openStart = starting.start;
  const startSaved = useCallback(
    async (into: VaultId, listed: ProcedureSummary) => {
      const unsaved = await saveOpenEditor(into, listed.path);
      if (unsaved !== null) {
        toast({ text: t("notes.failed", { name: listed.title, reason: errorReason(t, list, unsaved) }) });
        return;
      }
      try {
        const fresh = (await core.procedures(into)).find((p) => p.path === listed.path);
        bump();
        if (fresh !== undefined) openStart(fresh, null);
      } catch (raw: unknown) {
        toast({ text: t("notes.failed", { name: listed.title, reason: errorReason(t, list, toCoreError(raw)) }) });
      }
    },
    [core, bump, toast, t, list, openStart],
  );
  const start = (path: NotePath): (() => void) | null => {
    const procedure = vault === null ? undefined : procedures.get(path);
    return vault === null || procedure === undefined
      ? null
      : () => {
          void startSaved(vault, procedure);
        };
  };
  return { items, start, dialog: starting.dialog };
}

/** The procedure picker (R-3.6.118): the procedures offered here, by title; with none, the brief and New procedure. */
export function ProcedurePicker({
  vault,
  project,
  onPick,
  onNew,
  onClose,
}: {
  readonly vault: VaultId;
  /** A project's key: its own first, then the vault-wide ones; null: the vault-wide ones (§Q4 (a)). */
  readonly project: string | null;
  readonly onPick: (procedure: ProcedureSummary) => void;
  /** The brief's "New procedure": the picker closes, then the name is asked for. */
  readonly onNew: () => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const core = useCore();
  const source: PickerSource<ProcedureSummary> = {
    load: () => core.offeredProcedures(vault, project),
    search: t("procedure.search"),
    list: t("procedure.list"),
    none: t("procedure.introTitle"),
    noMatch: t("procedure.noMatch"),
  };
  return <NotePicker title={t("procedure.startCommand")} source={source} empty={<ProceduresIntro heading="h3" onNew={onNew} />} deps={[core, vault, project]} onPick={onPick} onClose={onClose} />;
}

/**
 * The one field's "Start procedure" (R-3.6.118): the vault-wide procedures, then the start dialog;
 * with none, the brief's "New procedure" asks for a name and makes one in the vault's `procedures/`.
 */
export function CommandStartProcedure({ vault, onClose }: { readonly vault: VaultId; readonly onClose: () => void }) {
  const started = useRunStarted();
  const [picked, setPicked] = useState<ProcedureSummary | null>(null);
  const [making, setMaking] = useState(false);
  if (making) return <CommandNewProcedure vault={vault} onClose={onClose} />;
  if (picked !== null) {
    return (
      <StartProcedureDialog
        procedure={picked}
        project={null}
        onClose={onClose}
        onStarted={(result, place) => {
          onClose();
          started(picked, result, place);
        }}
      />
    );
  }
  return (
    <ProcedurePicker
      vault={vault}
      project={null}
      onClose={onClose}
      onPick={setPicked}
      onNew={() => {
        setMaking(true);
      }}
    />
  );
}

/** The one field's "New procedure" (R-3.6.119): in the vault's `procedures/`. */
export function CommandNewProcedure({ vault, onClose }: { readonly vault: VaultId; readonly onClose: () => void }) {
  const t = useT();
  const make = useMakeProcedure();
  return (
    <NameDialog
      title={t("procedure.newTitle")}
      onClose={onClose}
      onSave={(name) => {
        onClose();
        void make(vault, "", name);
      }}
    />
  );
}

/** One procedure's row: its note, and Start (R-3.6.117). */
function ProcedureRow({
  procedure,
  project,
  current,
  onNavigate,
  onStart,
}: {
  readonly procedure: ProcedureSummary;
  readonly project: string | null;
  readonly current: boolean;
  readonly onNavigate?: (() => void) | undefined;
  readonly onStart: (procedure: ProcedureSummary, project: string | null) => void;
}) {
  const t = useT();
  const inVault = useInVault();
  return (
    <li className="nav__project procedure__row">
      <a className="nav__subitem" href={formatHash({ section: "notes", path: procedure.path, ...inVault(procedure.vault) })} aria-current={current ? "page" : undefined} onClick={onNavigate}>
        {procedure.title}
      </a>
      <RowMenu
        label={t("procedure.menu", { title: procedure.title })}
        items={[
          {
            key: "start",
            label: t("procedure.start"),
            onSelect: () => {
              onStart(procedure, project);
            },
          },
        ]}
        className="nav__project-menu"
        tabbable
      >
        <span aria-hidden="true">{GLYPHS.more}</span>
      </RowMenu>
    </li>
  );
}

/**
 * The Notes tab's "Procedures" (R-3.6.117): the open vault's vault-wide procedures by title, each
 * with "Start procedure…" in its "…", and "New procedure" as the "+"; shown once there is one.
 */
export function SidebarProcedures({ route, onNavigate }: { readonly route: Route; readonly onNavigate: () => void }) {
  const t = useT();
  const core = useCore();
  // The chosen vault's procedures, else the first open vault's (R-3.6.149, assumed 2026-12-07).
  const app = useAppState();
  const { revision } = app;
  const vault = app.target;
  const headingId = useId();
  const starting = useStartProcedure();
  const making = useNewProcedure();
  const loaded = useLoad(() => (vault === null ? Promise.resolve([]) : core.offeredProcedures(vault.id, null)), [core, vault, revision]);
  const shown = loaded.status === "ready" ? loaded.value : [];
  if (vault === null || shown.length === 0) return null;
  const openPath = route.section === "notes" ? route.path : undefined;
  return (
    <section className="sidebar__group" aria-labelledby={headingId}>
      <div className="section-head">
        <h2 id={headingId} className="section-head__title">
          {t("procedure.list")}
        </h2>
        <span className="section-head__actions">
          <AddButton
            label={t("procedure.new")}
            onClick={() => {
              making.open(vault.id, "");
            }}
          />
        </span>
      </div>
      <ul className="nav__subitems" aria-labelledby={headingId}>
        {shown.map((p) => (
          <ProcedureRow key={p.path} procedure={p} project={null} current={openPath === p.path} onNavigate={onNavigate} onStart={starting.start} />
        ))}
      </ul>
      {starting.dialog}
      {making.dialog}
    </section>
  );
}

/**
 * A project's Procedures tab (R-3.6.117, §Q4 (a)): the project's own procedures, then the
 * vault-wide ones, each with Start (the run goes into the project unless another place is picked),
 * and "New procedure" in the project's `procedures/`; with none, the brief (R-3.6.117).
 */
export function ProjectProcedures({ project }: { readonly project: ProjectSummary }) {
  const t = useT();
  const core = useCore();
  const { revision } = useAppState();
  const ownId = useId();
  const wideId = useId();
  const starting = useStartProcedure();
  const making = useNewProcedure();
  const loaded = useLoad(() => core.offeredProcedures(project.vault, project.key), [core, project.vault, project.key, revision]);
  const all = loaded.status === "ready" ? loaded.value : [];
  const own = all.filter((p) => p.project === project.key);
  const wide = all.filter((p) => p.project !== project.key);
  const group = (id: string, title: string, items: readonly ProcedureSummary[]) =>
    items.length === 0 ? null : (
      <section className="procedure__group" aria-labelledby={id}>
        <h2 id={id} className="section-head__title">
          {title}
        </h2>
        <ul className="nav__subitems" aria-labelledby={id}>
          {items.map((p) => (
            <ProcedureRow key={p.path} procedure={p} project={project.key} current={false} onStart={starting.start} />
          ))}
        </ul>
      </section>
    );
  const makeHere = () => {
    making.open(project.vault, project.folder);
  };
  // With none, the brief holds the one "New procedure" (R-3.6.117).
  const none = loaded.status === "ready" && all.length === 0;
  return (
    <div className="procedures">
      {!none && (
        <div className="procedures__bar">
          <button type="button" className="button" onClick={makeHere}>
            {t("procedure.new")}
          </button>
        </div>
      )}
      {none && <ProceduresIntro heading="h2" onNew={makeHere} />}
      {group(ownId, t("procedure.own"), own)}
      {group(wideId, t("procedure.vaultWide"), wide)}
      {starting.dialog}
      {making.dialog}
    </div>
  );
}
