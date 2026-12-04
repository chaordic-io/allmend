// SPDX-License-Identifier: AGPL-3.0-or-later
// The one field, "Search or type a command" (R-3.6.3, R-3.6.54; docs/decisions/2026-11-29-one-search-field-for-search-quick-open-and-commands-the-note.md):
// a dialog with one combobox, opened by Mod+K, Mod+O, the field atop the sidebar and the narrow
// layout's magnifying glass. Typing lists notes by title and path, open tasks and PDF pages
// (R-3.2.48) through ranked search (R-3.2.29), then the matching commands; a leading `>` lists commands only; the last row is
// always "Search everywhere", which opens the search page (R-3.6.55) with the text. While the
// field is empty, the notes opened lately on this device (../notes/recent.ts) come first.
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { NotePath, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState, useRevision } from "../AppState";
import { arrowStep, filterCommands, type Command } from "../commands";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { Dialog } from "../Dialog";
import { RECENT_LIMIT, useRecentNotes } from "../notes/recent";
import { GLYPHS } from "../format";
import { groupChoices, GroupedList, ListOption, type Indexed } from "../GroupedList";
import { useLoad, type Load } from "../useLoad";
import type { Route } from "../../routing/routes";
import { useTabTitle } from "../layout/tabTitle";

/** How many notes the field lists. */
export const NOTE_LIMIT = 10;
/** How many tasks it lists. */
export const TASK_LIMIT = 5;
/** How many PDF hits it lists, after the tasks (R-3.6.54; §Q3 of docs/proposals/pdf-search.md). */
export const FILE_LIMIT = 3;
/** How long typing pauses before the field is searched. */
export const SEARCH_DELAY_MS = 120;
/** What makes the rest of the text a command filter only. */
export const COMMANDS_ONLY = ">";

/** One row of the list, in the order the rows are shown. */
type Choice =
  /** An open tab, listed on a phone while the field is empty (R-3.6.111). */
  | { readonly kind: "tab"; readonly id: string; readonly route: Route; readonly current: boolean }
  | { readonly kind: "note"; readonly vault: VaultId; readonly path: NotePath; readonly title: string; readonly recent: boolean }
  | { readonly kind: "task"; readonly vault: VaultId; readonly path: NotePath; readonly line: number; readonly title: string }
  | { readonly kind: "file"; readonly vault: VaultId; readonly path: NotePath; readonly page: number; readonly title: string }
  | { readonly kind: "command"; readonly command: Command }
  | { readonly kind: "search"; readonly text: string };

/** What a load answered, or the error it failed with, and the `key` it answers. */
type Answer<T> = { readonly key: string } & ({ readonly ok: true; readonly value: T } | { readonly ok: false; readonly error: CoreError });

/** `load`, tagged with the `key` it answers, its failure an answer too. */
function answer<T>(key: string, load: Promise<T>): Promise<Answer<T>> {
  return load.then(
    (value) => ({ key, ok: true as const, value }),
    (raw: unknown) => ({ key, ok: false as const, error: toCoreError(raw) }),
  );
}

/** Whether `load` has answered `key`: a reload keeps the earlier answer until the new one arrives. */
function answered<T>(load: Load<Answer<T>>, key: string): boolean {
  return load.status === "ready" && load.value.key === key;
}

/** `text`, once it has stayed the same for `delay` ms. */
export function useSettled(text: string, delay: number): string {
  const [settled, setSettled] = useState(text);
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setSettled(text);
    }, delay);
    return () => {
      window.clearTimeout(timer);
    };
  }, [text, delay]);
  return settled;
}

/** The field's text read: whether it asks for commands only, and the words to match. */
export function readField(text: string): { readonly commandsOnly: boolean; readonly query: string } {
  const start = text.trimStart();
  const commandsOnly = start.startsWith(COMMANDS_ONLY);
  return { commandsOnly, query: (commandsOnly ? start.slice(COMMANDS_ONLY.length) : start).trim() };
}

/** An open tab's name, as its strip says it. */
function TabName({ route }: { readonly route: Route }) {
  return <span className="palette__hit-title">{useTabTitle(route)}</span>;
}

export function SearchOrCommand({
  commands,
  onClose,
  onOpen,
  onOpenBeside,
  onSearch,
  openTabs,
  onTab,
}: {
  readonly commands: readonly Command[];
  readonly onClose: () => void;
  /** Opens a note, at a task's line for a task; a PDF at its page. */
  readonly onOpen: (vault: VaultId, path: NotePath, line?: number, page?: number) => void;
  /** Mod+Enter: opens a note in the other pane (R-3.6.107); without it, as Enter does. */
  readonly onOpenBeside?: (vault: VaultId, path: NotePath, line?: number, page?: number) => void;
  /** Opens the search page with the text ("Search everywhere"). */
  readonly onSearch: (text: string) => void;
  /** The open tabs, listed first while the field is empty (a phone, R-3.6.111). */
  readonly openTabs?: readonly { readonly id: string; readonly route: Route; readonly current: boolean }[];
  /** Shows an open tab. */
  readonly onTab?: (id: string) => void;
}) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const { scope, vaults, revision } = useAppState();
  const titleId = useId();
  const listId = useId();
  const [text, setText] = useState("");
  const [active, setActive] = useState(0);
  // Enter pressed before the typed text's hits came back: the row selected then runs once they
  // arrive, so a fast "landing" + Enter never opens whatever the list showed a moment before.
  const enterPending = useRef(false);
  const { commandsOnly, query } = readField(text);
  // With no vault open there is nothing to find: commands only, and no search row.
  const findable = (vaults?.length ?? 0) > 0;
  const wanted = findable && !commandsOnly;
  const settled = useSettled(query, SEARCH_DELAY_MS);
  const recent = useRecentNotes();
  const several = (vaults?.length ?? 0) > 1;

  // With the field empty: the recent notes that still exist, then the rest in the core's order.
  // Only those few notes are read, and only the first notes listed: the field shows NOTE_LIMIT
  // notes, and reads them again on every change while it is open.
  const empty = settled === "";
  const recentInScope = useMemo(() => {
    const open = new Set((vaults ?? []).map((v) => v.id as string));
    return recent.filter((r) => open.has(r.vault) && (scope.kind === "all" || r.vault === scope.vault));
  }, [recent, vaults, scope]);
  // The loads answer the text they were made for, so an earlier text's answer is never taken
  // for the current one's.
  const emptyKey = `${String(wanted)}|${String(empty)}`;
  const foundKey = `${String(wanted)}|${settled}`;
  const notesRev = useRevision("notes", "files", "projects");
  const recentNotes = useLoad(
    () =>
      answer(
        emptyKey,
        wanted && empty
          ? Promise.all(
              recentInScope.map((r) =>
                core.readNote(r.vault as VaultId, r.path as NotePath).then(
                  (doc) => ({ vault: r.vault as VaultId, path: r.path as NotePath, title: doc.parsed.title }),
                  // A note gone is left out.
                  () => null,
                ),
              ),
            )
          : Promise.resolve([]),
      ),
    [core, recentInScope, notesRev, wanted, empty],
  );
  // Enough for NOTE_LIMIT rows once the recent notes among them are left out.
  const notes = useLoad(() => answer(emptyKey, wanted && empty ? core.listNotes(scope, NOTE_LIMIT + RECENT_LIMIT) : Promise.resolve([])), [core, scope, revision, wanted, empty]);
  // Notes by title and path (quick open's ranking), and the open tasks, as the search page starts.
  const found = useLoad(
    () =>
      answer(
        foundKey,
        !wanted || empty
          ? Promise.resolve(null)
          : Promise.all([
              core.search(scope, { text: settled, kind: "notes", titles: true, limit: NOTE_LIMIT, locale: intl.locale }),
              core.search(scope, { text: settled, kind: "tasks", status: "open", limit: TASK_LIMIT, locale: intl.locale }),
              core.search(scope, { text: settled, kind: "files", limit: FILE_LIMIT, locale: intl.locale }),
            ]),
      ),
    [core, scope, notesRev, wanted, settled, intl.locale],
  );

  const choices = useMemo<readonly Choice[]>(() => {
    const items: Choice[] = [];
    if (empty && text.trim() === "" && openTabs !== undefined) items.push(...openTabs.map((tab) => ({ kind: "tab" as const, ...tab })));
    if (wanted && empty && notes.status === "ready" && notes.value.ok && recentNotes.status === "ready" && recentNotes.value.ok) {
      const key = (vault: string, path: string) => `${vault}\u0000${path}`;
      const first = recentNotes.value.value.filter((c) => c !== null);
      const shown = new Set(first.map((c) => key(c.vault, c.path)));
      const rest = notes.value.value.filter((n) => !shown.has(key(n.vault, n.path)));
      items.push(
        ...[...first.map((c) => ({ ...c, recent: true })), ...rest.map((n) => ({ vault: n.vault, path: n.path, title: n.title, recent: false }))]
          .slice(0, NOTE_LIMIT)
          .map((c) => ({ kind: "note" as const, ...c })),
      );
    }
    if (wanted && !empty && found.status === "ready" && found.value.ok && found.value.value !== null) {
      const [noteHits, taskHits, fileHits] = found.value.value;
      items.push(...noteHits.hits.filter((h) => h.kind === "note").map((h) => ({ kind: "note" as const, vault: h.vault, path: h.path, title: h.title, recent: false })));
      items.push(...taskHits.hits.filter((h) => h.kind === "task").map((h) => ({ kind: "task" as const, vault: h.vault, path: h.path, line: h.line, title: h.title })));
      items.push(...fileHits.hits.filter((h) => h.kind === "file").map((h) => ({ kind: "file" as const, vault: h.vault, path: h.path, page: h.page ?? 1, title: h.title })));
    }
    const matching = filterCommands(commands, query, intl.locale);
    for (const group of ["navigate", "actions"] as const) items.push(...matching.filter((c) => c.group === group).map((command) => ({ kind: "command" as const, command })));
    if (wanted) items.push({ kind: "search", text: query });
    return items;
  }, [wanted, empty, notes, recentNotes, found, commands, query, intl.locale, openTabs, text]);

  const selected = Math.min(active, Math.max(choices.length - 1, 0));
  const current = choices[selected];
  const optionId = (i: number) => `${listId}-${String(i)}`;
  const vaultName = (id: string) => vaults?.find((v) => v.id === id)?.name ?? id;

  /** Mod+Enter was pressed: a note or task opens beside (R-3.6.54). */
  const beside = useRef(false);
  const run = useCallback(
    (choice: Choice | undefined) => {
      // An unavailable command stays listed and does nothing; the field stays open (R-3.6.136).
      if (choice === undefined) return;
      if (choice.kind === "command" && choice.command.disabled !== undefined) {
        // A refused Mod+Enter leaves the next pick (a click, say) opening in the shown tab.
        beside.current = false;
        return;
      }
      const open = beside.current && onOpenBeside !== undefined ? onOpenBeside : onOpen;
      beside.current = false;
      onClose();
      if (choice.kind === "tab") onTab?.(choice.id);
      else if (choice.kind === "note") open(choice.vault, choice.path);
      else if (choice.kind === "task") open(choice.vault, choice.path, choice.line);
      else if (choice.kind === "file") open(choice.vault, choice.path, undefined, choice.page);
      else if (choice.kind === "command") choice.command.run();
      else onSearch(choice.text);
    },
    [onClose, onOpen, onOpenBeside, onSearch, onTab],
  );
  // Until the settled text's own answer arrives; the list meanwhile shows the earlier one.
  const searching = wanted && (settled !== query || (empty ? !answered(notes, emptyKey) || !answered(recentNotes, emptyKey) : !answered(found, foundKey)));
  useEffect(() => {
    // Once the answer for the text Enter was pressed on is in, the Enter is spent: it runs the
    // row selected, and a later change runs nothing.
    if (!enterPending.current || searching) return;
    enterPending.current = false;
    run(current);
  }, [searching, current, run]);

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    const next = arrowStep(event.key, selected, choices.length);
    if (next !== null) {
      event.preventDefault();
      setActive(next);
    } else if (event.key === "Enter") {
      // Mod+Enter opens a note beside the open one, in the other pane, where the layout has
      // room; else in a new tab (R-3.6.54, R-3.6.107).
      event.preventDefault();
      beside.current = event.metaKey || event.ctrlKey;
      if (searching) enterPending.current = true;
      else run(current);
    }
  };

  const failure = <T,>(load: Load<Answer<T>>): CoreError | null => (load.status === "ready" && !load.value.ok ? load.value.error : null);
  const failed = !wanted ? null : empty ? failure(notes) : failure(found);
  const groups = groupChoices(choices, [
    { key: "tabs", label: t("tabs.open"), test: (c) => c.kind === "tab" },
    { key: "recent", label: t("notes.recent"), test: (c) => c.kind === "note" && c.recent },
    { key: "notes", label: t("nav.notes"), test: (c) => c.kind === "note" && !c.recent },
    { key: "tasks", label: t("sidebar.tasks"), test: (c) => c.kind === "task" },
    { key: "files", label: t("search.kind.files"), test: (c) => c.kind === "file" },
    { key: "navigate", label: t("palette.group.navigate"), test: (c) => c.kind === "command" && c.command.group === "navigate" },
    { key: "actions", label: t("palette.group.actions"), test: (c) => c.kind === "command" && c.command.group === "actions" },
  ]);
  const lastAt = choices.findIndex((c) => c.kind === "search");
  const lastChoice = choices[lastAt];
  const nothing = failed === null && !searching && groups.length === 0;

  const option = ({ c, i }: Indexed<Choice>) => (
    <ListOption
      key={c.kind === "command" ? `command:${c.command.id}` : c.kind === "search" ? "search" : c.kind === "tab" ? `tab:${c.id}` : `${c.kind}:${c.vault}:${c.path}:${c.kind === "task" ? String(c.line) : c.kind === "file" ? String(c.page) : ""}`}
      id={optionId(i)}
      selected={i === selected}
      disabled={c.kind === "command" && c.command.disabled !== undefined}
      className={`palette__option${c.kind === "note" || c.kind === "task" || c.kind === "file" ? " palette__option--hit" : ""}${c.kind === "search" ? " palette__option--search" : ""}`}
      onPick={() => {
        run(c);
      }}
    >
      {c.kind === "tab" ? (
        <>
          <TabName route={c.route} />
          {c.current && <span className="palette__hit-path">{t("tabs.current")}</span>}
        </>
      ) : c.kind === "command" ? (
        <>
          {c.command.label}
          {c.command.disabled !== undefined && <span className="palette__hit-path">{c.command.disabled}</span>}
          {c.command.shortcut !== undefined && (
            <kbd className="kbd kbd--quiet palette__shortcut" aria-hidden="true">
              {c.command.shortcut}
            </kbd>
          )}
        </>
      ) : c.kind === "search" ? (
        <>
          <svg className="palette__icon" viewBox="0 0 24 24" aria-hidden="true">
            <path d="M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4" />
          </svg>
          <span className="palette__search-text">{c.text === "" ? t("palette.searchPage") : t("palette.searchEverywhere", { text: c.text })}</span>
        </>
      ) : (
        <>
          <span className="palette__hit-title">
            {c.title}
            {c.kind === "file" && (
              <>
                {GLYPHS.separator}
                {t("search.page", { page: intl.formatNumber(c.page) })}
              </>
            )}
          </span>
          <span className="palette__hit-path">
            {several && (
              <>
                {vaultName(c.vault)}
                {GLYPHS.separator}
              </>
            )}
            {c.path}
          </span>
        </>
      )}
    </ListOption>
  );

  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="palette">
      <h2 id={titleId} className="visually-hidden">
        {t("palette.title")}
      </h2>
      <input
        className="palette__input"
        type="text"
        role="combobox"
        aria-expanded="true"
        aria-autocomplete="list"
        aria-controls={listId}
        aria-activedescendant={current === undefined ? undefined : optionId(selected)}
        aria-label={t("palette.title")}
        placeholder={t(findable ? "palette.placeholder" : "palette.commandsPlaceholder")}
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          setActive(0);
          enterPending.current = false;
        }}
        onKeyDown={onKeyDown}
      />
      <GroupedList
        id={listId}
        label={t("palette.title")}
        groups={groups}
        option={option}
        before={
          <>
            {failed !== null && <CoreErrorMessage error={failed} />}
            {nothing && <p className="palette__empty">{t(wanted ? "palette.nothing" : "palette.empty")}</p>}
          </>
        }
        last={lastChoice === undefined ? undefined : option({ c: lastChoice, i: lastAt })}
      />
    </Dialog>
  );
}
