// SPDX-License-Identifier: AGPL-3.0-or-later
// Templates in the app (R-3.6.104; docs/proposals/notes-round.md §3.1): the template picker, and the
// flows that use it — "New note from template…" (the notes tree's "+" and a folder's menu, the one
// field's command), "Add tasks from template…" (a task list's "…"), "Use as daily template" (a
// template's row menu) and "Add starter templates" (R-3.6.146: Settings and the templates folder's menu). The core lists the templates, expands them and writes every change
// (R-3.10.39): the UI never reads or fills a template's text itself.
import { useCallback, useId, useMemo, useState, type ReactNode } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { NotePath, NoteSummary, TaskTarget, VaultId, VaultSummary } from "../../core/types";
import { useList, useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { arrowStep, matchesWords } from "../commands";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { Dialog } from "../Dialog";
import { errorReason } from "../errors";
import { go } from "../go";
import { ListOption } from "../GroupedList";
import type { MenuItem } from "../Menu";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";
import { useUndoToast } from "../tasks/useTaskActions";
import { NameDialog } from "./NotesDialogs";

/** The templates whose title holds every word of `query` (case and accents folded), in the core's order (by title). */
export function matchTemplates<N extends NoteSummary>(templates: readonly N[], query: string, locale: string): readonly N[] {
  return templates.filter((template) => matchesWords(template.title, query, locale));
}

/** What a note picker lists and says: its notes (loaded again on every change) and its words. */
export interface PickerSource<N extends NoteSummary> {
  readonly load: () => Promise<readonly N[]>;
  /** The field's label and placeholder. */
  readonly search: string;
  /** The list's label. */
  readonly list: string;
  /** What it says with nothing to list, and with nothing matching. */
  readonly none: string;
  readonly noMatch: string;
}

/**
 * A note picker (R-3.6.104, R-3.6.117): a dialog holding a combobox over some notes by title, as the one
 * field's (R-3.6.54). Arrows move, Enter or a click picks, Escape closes. With nothing to list it
 * says where such notes come from.
 */
export function NotePicker<N extends NoteSummary>({
  title,
  source,
  deps,
  empty,
  onPick,
  onClose,
}: {
  /** The dialog's title, what the pick is for. */
  readonly title: string;
  readonly source: PickerSource<N>;
  /** What `source.load` reads, so it is called again when one changes. */
  readonly deps: readonly unknown[];
  /** What it shows instead of `source.none` with nothing to list, below the list (it may hold buttons, which a listbox can't). */
  readonly empty?: ReactNode;
  readonly onPick: (note: N) => void;
  readonly onClose: () => void;
}) {
  const intl = useIntl();
  const { revision } = useAppState();
  const titleId = useId();
  const listId = useId();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const loaded = useLoad(source.load, [...deps, revision]);
  const all = loaded.status === "ready" ? loaded.value : [];
  const shown = matchTemplates(all, query, intl.locale);
  const selected = Math.min(active, Math.max(shown.length - 1, 0));
  const current = shown[selected];
  const optionId = (i: number) => `${listId}-${String(i)}`;

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    const next = arrowStep(event.key, selected, shown.length);
    if (next !== null) {
      event.preventDefault();
      setActive(next);
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (current !== undefined) onPick(current);
    }
  };

  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="palette template-picker">
      <h2 id={titleId} className="dialog__title">
        {title}
      </h2>
      <input
        className="palette__input"
        type="text"
        role="combobox"
        aria-expanded="true"
        aria-autocomplete="list"
        aria-controls={listId}
        aria-activedescendant={current === undefined ? undefined : optionId(selected)}
        aria-label={source.search}
        placeholder={source.search}
        autoComplete="off"
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setActive(0);
        }}
        onKeyDown={onKeyDown}
      />
      <div id={listId} role="listbox" aria-label={source.list} className="palette__list">
        {loaded.status === "error" && <CoreErrorMessage error={loaded.error} />}
        {loaded.status === "ready" && all.length === 0 && empty === undefined && <p className="palette__empty">{source.none}</p>}
        {loaded.status === "ready" && all.length > 0 && shown.length === 0 && <p className="palette__empty">{source.noMatch}</p>}
        {shown.map((note, i) => (
          <ListOption
            key={note.path}
            id={optionId(i)}
            selected={i === selected}
            className="palette__option palette__option--hit"
            onPick={() => {
              onPick(note);
            }}
          >
            <span className="palette__hit-title">{note.title}</span>
            <span className="palette__hit-path">{note.path}</span>
          </ListOption>
        ))}
      </div>
      {loaded.status === "ready" && all.length === 0 && empty}
    </Dialog>
  );
}

/** The template picker (R-3.6.104): the vault's template notes by title. */
export function TemplatePicker({
  vault,
  title,
  onPick,
  onClose,
}: {
  readonly vault: VaultId;
  /** The dialog's title, what the pick is for ("New note from template", "Insert template"). */
  readonly title: string;
  readonly onPick: (template: NoteSummary) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const core = useCore();
  const source: PickerSource<NoteSummary> = {
    load: () => core.templates(vault),
    search: t("template.search"),
    list: t("template.list"),
    none: t("template.none"),
    noMatch: t("template.noMatch"),
  };
  return <NotePicker title={title} source={source} deps={[core, vault]} onPick={onPick} onClose={onClose} />;
}

/**
 * "New note from template…" (R-3.6.104): the picker, then the usual name dialog; `onCreate` makes
 * the note (`create_note` with `template`).
 */
export function NewNoteFromTemplate({
  vault,
  folderLabel,
  onCreate,
  onClose,
}: {
  readonly vault: VaultId;
  /** The folder the note goes in, as the name dialog names it. */
  readonly folderLabel: string;
  readonly onCreate: (name: string, template: NotePath) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const [template, setTemplate] = useState<NoteSummary | null>(null);
  if (template === null) return <TemplatePicker vault={vault} title={t("template.newNoteCommand")} onPick={setTemplate} onClose={onClose} />;
  return (
    <NameDialog
      title={t("notes.newNoteTitle", { folder: folderLabel })}
      onSave={(name) => {
        onCreate(name, template.path);
      }}
      onClose={onClose}
    />
  );
}

/** The one field's "New note from template" (R-3.6.104): the note goes at the vault's top level and opens. */
export function CommandNewNoteFromTemplate({ vault, onClose }: { readonly vault: VaultId; readonly onClose: () => void }) {
  const t = useT();
  const list = useList();
  const core = useCore();
  const toast = useToast();
  const inVault = useInVault();
  const { bump } = useAppState();
  return (
    <NewNoteFromTemplate
      vault={vault}
      folderLabel={t("notes.topLevel")}
      onClose={onClose}
      onCreate={(name, template) => {
        onClose();
        core.applyOps(vault, [{ kind: "create_note", folder: "", name, template }]).then(
          (result) => {
            bump();
            if (result.created !== null) go(formatHash({ section: "notes", path: result.created, ...inVault(vault) }));
          },
          (raw: unknown) => {
            toast({ text: t("notes.failed", { name, reason: errorReason(t, list, toCoreError(raw)) }) });
          },
        );
      }}
    />
  );
}

/**
 * "Add tasks from template…" in a task list's "…" (R-3.6.104): the list's one place tasks are added
 * to (`target` in `vault`); its line for the menu and the picker it opens. A template with no tasks
 * says so; the change can be undone from the toast.
 */
export function useAddTasksFromTemplate(vault: VaultId | null, target: TaskTarget | null): { readonly item: MenuItem | null; readonly dialog: React.ReactNode } {
  const t = useT();
  const list = useList();
  const core = useCore();
  const toast = useToast();
  const undoToast = useUndoToast();
  const { bump } = useAppState();
  const [open, setOpen] = useState(false);
  const add = useCallback(
    (into: VaultId, place: TaskTarget, template: NoteSummary) => {
      core.applyOps(into, [{ kind: "add_tasks_from_template", template: template.path, target: place }]).then(
        (result) => {
          bump();
          undoToast(into, result, t("template.tasksAdded", { name: template.title }));
        },
        (raw: unknown) => {
          const error = toCoreError(raw);
          // The core refuses a template without tasks as `invalid` (R-3.10.39): said in words.
          toast({
            text: error.code === "invalid" && error.field === "template" ? t("template.noTasks", { name: template.title }) : t("template.addFailed", { name: template.title, reason: errorReason(t, list, error) }),
          });
        },
      );
    },
    [core, bump, undoToast, toast, t, list],
  );
  if (vault === null || target === null) return { item: null, dialog: null };
  return {
    item: {
      key: "addTasksFromTemplate",
      label: t("template.addTasks"),
      onSelect: () => {
        setOpen(true);
      },
    },
    dialog: open ? (
      <TemplatePicker
        vault={vault}
        title={t("template.addTasksTitle")}
        onPick={(template) => {
          setOpen(false);
          add(vault, target, template);
        }}
        onClose={() => {
          setOpen(false);
        }}
      />
    ) : null,
  };
}

/** "Use as daily template" (R-3.6.104): sets `daily_template` (R-3.3.98); a toast says so, with Undo when the core recorded a change. */
export function useSetDailyTemplate(): (vault: VaultId, template: NoteSummary) => void {
  const t = useT();
  const list = useList();
  const core = useCore();
  const toast = useToast();
  const undoToast = useUndoToast();
  const { bump } = useAppState();
  return useCallback(
    (vault, template) => {
      core.applyOps(vault, [{ kind: "set_daily_template", template: template.path }]).then(
        (result) => {
          bump();
          undoToast(vault, result, t("template.dailySet", { name: template.title }));
        },
        (raw: unknown) => {
          toast({ text: t("template.dailyFailed", { reason: errorReason(t, list, toCoreError(raw)) }) });
        },
      );
    },
    [core, bump, undoToast, toast, t, list],
  );
}

/** Whether `folder` (a notes tree path) is `vault`'s templates folder (R-3.6.146): the config's name, letter case ignored. */
const plainFolder = (path: string) => path.replace(/^\/+|\/+$/g, "").toLowerCase();

export function isTemplatesFolder(vault: VaultSummary, folder: string): boolean {
  return plainFolder(vault.templates) !== "" && plainFolder(folder) === plainFolder(vault.templates);
}

/** Whether a note is a template: in the templates folder, at any depth (R-3.1.75). */
export function isTemplateNote(vault: VaultSummary, path: string): boolean {
  const folder = plainFolder(vault.templates);
  return folder !== "" && plainFolder(path).startsWith(`${folder}/`);
}

/**
 * "Add starter templates" (R-3.6.146): the core writes the starter templates the vault lacks, in
 * the app's language (R-3.10.50); a toast says how many, with Undo, or that all are there.
 */
export function useAddStarterTemplates(): (vault: VaultSummary) => void {
  const t = useT();
  const list = useList();
  const intl = useIntl();
  const core = useCore();
  const toast = useToast();
  const undoToast = useUndoToast();
  const { bump } = useAppState();
  return useCallback(
    (vault) => {
      core.applyOps(vault.id, [{ kind: "add_starter_templates", locale: intl.locale }]).then(
        (result) => {
          bump();
          const count = result.files.length;
          if (count === 0) toast({ text: t("template.startersThere", { vault: vault.name }) });
          else undoToast(vault.id, result, t("template.startersAdded", { count, vault: vault.name }));
        },
        (raw: unknown) => {
          toast({ text: t("template.startersFailed", { vault: vault.name, reason: errorReason(t, list, toCoreError(raw)) }) });
        },
      );
    },
    [core, bump, undoToast, toast, t, list, intl.locale],
  );
}

/** The template notes of `vault`, by path, for the menus that offer "Use as daily template". */
export function useTemplatePaths(vault: VaultId): ReadonlyMap<string, NoteSummary> {
  const core = useCore();
  const { revision } = useAppState();
  const loaded = useLoad(() => core.templates(vault), [core, vault, revision]);
  return useMemo(() => (loaded.status === "ready" ? new Map(loaded.value.map((n) => [n.path, n])) : new Map<string, NoteSummary>()), [loaded]);
}
