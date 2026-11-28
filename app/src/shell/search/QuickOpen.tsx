// Quick open (R-3.6.54): a dialog with one field that finds notes by title and path through
// ranked search (R-3.2.29, `titles: true`); while the field is empty, the notes opened lately on
// this device (../notes/recent.ts, the Notes tab's "Recent") come first, then the vaults' first
// other notes.
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { NotePath, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { arrowStep } from "../commands";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { Dialog } from "../Dialog";
import { RECENT_LIMIT, useRecentNotes } from "../notes/recent";
import { GLYPHS } from "../format";
import { useLoad, type Load } from "../useLoad";

/** How many notes the dialog lists. */
export const QUICK_OPEN_LIMIT = 20;
/** How long typing pauses before the field is searched. */
export const SEARCH_DELAY_MS = 120;

interface Choice {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly title: string;
  readonly recent: boolean;
}

/** What a load answered, or the error it failed with, and the `key` (the text) it answers. */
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

export function QuickOpen({ onClose, onOpen }: { readonly onClose: () => void; readonly onOpen: (vault: VaultId, path: NotePath) => void }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const { scope, vaults, revision } = useAppState();
  const titleId = useId();
  const listId = useId();
  const [text, setText] = useState("");
  const [active, setActive] = useState(0);
  // Enter pressed before the typed text's hits came back: the first of them opens when they
  // arrive, so a fast "landing" + Enter never opens whatever the list showed a moment before.
  const enterPending = useRef(false);
  const settled = useSettled(text.trim(), SEARCH_DELAY_MS);
  const recent = useRecentNotes();
  const several = (vaults?.length ?? 0) > 1;

  // With the field empty: the recent notes that still exist, then the rest in the core's order.
  // Only those few notes are read, and only the first notes listed: the dialog shows
  // QUICK_OPEN_LIMIT rows, and reads them again on every change while it is open.
  const empty = settled === "";
  const recentInScope = useMemo(() => {
    const open = new Set((vaults ?? []).map((v) => v.id as string));
    return recent.filter((r) => open.has(r.vault) && (scope.kind === "all" || r.vault === scope.vault));
  }, [recent, vaults, scope]);
  // The loads answer the text they were made for, so an earlier text's answer is never taken
  // for the current one's.
  const emptyKey = String(empty);
  const recentNotes = useLoad(
    () =>
      answer(
        emptyKey,
        empty
          ? Promise.all(
            recentInScope.map((r) =>
              core.readNote(r.vault as VaultId, r.path as NotePath).then(
                (doc) => ({ vault: r.vault as VaultId, path: r.path as NotePath, title: doc.parsed.title, recent: true }),
                // A note gone is left out.
                () => null,
              ),
            ),
          )
          : Promise.resolve([]),
      ),
    [core, recentInScope, revision, empty],
  );
  // Enough for QUICK_OPEN_LIMIT rows once the recent notes among them are left out.
  const notes = useLoad(() => answer(emptyKey, empty ? core.listNotes(scope, QUICK_OPEN_LIMIT + RECENT_LIMIT) : Promise.resolve([])), [core, scope, revision, empty]);
  const found = useLoad(
    () =>
      answer(
        settled,
        settled === "" ? Promise.resolve(null) : core.search(scope, { text: settled, kind: "notes", titles: true, limit: QUICK_OPEN_LIMIT, locale: intl.locale }),
      ),
    [core, scope, revision, settled, intl.locale],
  );
  const choices = useMemo<readonly Choice[]>(() => {
    if (empty) {
      if (notes.status !== "ready" || !notes.value.ok || recentNotes.status !== "ready" || !recentNotes.value.ok) return [];
      const key = (vault: string, path: string) => `${vault}\u0000${path}`;
      const first = recentNotes.value.value.filter((c) => c !== null);
      const shown = new Set(first.map((c) => key(c.vault, c.path)));
      const rest = notes.value.value.filter((n) => !shown.has(key(n.vault, n.path))).map((n) => ({ vault: n.vault, path: n.path, title: n.title, recent: false }));
      return [...first, ...rest].slice(0, QUICK_OPEN_LIMIT);
    }
    if (found.status !== "ready" || !found.value.ok || found.value.value === null) return [];
    return found.value.value.hits.filter((h) => h.kind === "note").map((h) => ({ vault: h.vault, path: h.path, title: h.title, recent: false }));
  }, [empty, notes, recentNotes, found]);
  const selected = Math.min(active, Math.max(choices.length - 1, 0));
  const current = choices[selected];
  const optionId = (i: number) => `${listId}-${String(i)}`;
  const vaultName = (id: string) => vaults?.find((v) => v.id === id)?.name ?? id;

  const open = useCallback(
    (choice: Choice | undefined) => {
      if (choice === undefined) return;
      onClose();
      onOpen(choice.vault, choice.path);
    },
    [onClose, onOpen],
  );
  // Until the settled text's own answer arrives; the list meanwhile shows the earlier one.
  const searching = settled !== text.trim() || (empty ? !answered(notes, emptyKey) || !answered(recentNotes, emptyKey) : !answered(found, settled));
  useEffect(() => {
    // Once the answer for the text Enter was pressed on is in, the Enter is spent: it opens the
    // first match, and with no match at all nothing opens, then or after a later change.
    if (!enterPending.current || searching) return;
    enterPending.current = false;
    open(current);
  }, [searching, current, open]);

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    const next = arrowStep(event.key, selected, choices.length);
    if (next !== null) {
      event.preventDefault();
      setActive(next);
    } else if (event.key === "Enter") {
      // Mod+Enter opens it beside the open note where the layout has room (R-3.6.54); the app
      // has one note pane so far (06 "Later": split view), so it opens it as Enter does.
      event.preventDefault();
      if (searching) enterPending.current = true;
      else open(current);
    }
  };

  const failure = <T,>(load: Load<Answer<T>>): CoreError | null => (load.status === "ready" && !load.value.ok ? load.value.error : null);
  const failed = empty ? failure(notes) : failure(found);
  const loading = searching;
  const groups = [
    { key: "recent", label: t("notes.recent"), items: choices.map((c, i) => ({ c, i })).filter(({ c }) => c.recent) },
    { key: "notes", label: t("nav.notes"), items: choices.map((c, i) => ({ c, i })).filter(({ c }) => !c.recent) },
  ].filter((g) => g.items.length > 0);

  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="palette quick-open">
      <h2 id={titleId} className="visually-hidden">
        {t("quickOpen.title")}
      </h2>
      <input
        className="palette__input"
        type="text"
        role="combobox"
        aria-expanded="true"
        aria-autocomplete="list"
        aria-controls={listId}
        aria-activedescendant={current === undefined ? undefined : optionId(selected)}
        aria-label={t("quickOpen.title")}
        placeholder={t("quickOpen.placeholder")}
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          setActive(0);
          enterPending.current = false;
        }}
        onKeyDown={onKeyDown}
      />
      <div id={listId} role="listbox" aria-label={t("quickOpen.title")} className="palette__list">
        {failed !== null && <CoreErrorMessage error={failed} />}
        {failed === null && !loading && choices.length === 0 && <p className="palette__empty">{t("quickOpen.empty")}</p>}
        {groups.map((group) => (
          <div key={group.key} role="group" aria-label={group.label}>
            <p className="palette__group" aria-hidden="true">
              {group.label}
            </p>
            {group.items.map(({ c, i }) => (
              <div
                key={`${c.vault}:${c.path}`}
                id={optionId(i)}
                role="option"
                aria-selected={i === selected}
                className="palette__option quick-open__option"
                onMouseDown={(event) => {
                  event.preventDefault();
                  open(c);
                }}
              >
                <span className="quick-open__title">{c.title}</span>
                <span className="quick-open__path">
                  {several && (
                    <>
                      {vaultName(c.vault)}
                      {GLYPHS.separator}
                    </>
                  )}
                  {c.path}
                </span>
              </div>
            ))}
          </div>
        ))}
      </div>
    </Dialog>
  );
}
