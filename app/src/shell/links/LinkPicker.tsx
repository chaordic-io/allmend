// SPDX-License-Identifier: AGPL-3.0-or-later
// "Link to…", the one picker (R-3.6.98; docs/proposals/friendlier-linking.md §3.4): Mod+K and the
// toolbar's Link button in a note's text, Mod+K in a task title being edited. A combobox over a
// grouped listbox at the selection: Notes, Projects, Headings, Tasks, then "Create note “…”" or
// "Link to <address>". On a link it first offers "Change link…" and "Remove link". The link's
// text is the core's (`linkFor`), so the UI writes no link syntax.
import { useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { NotePath, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { arrowStep } from "../commands";
import { CoreErrorMessage } from "../CoreErrorMessage";
import type { CardAnchor } from "../editor/linkCard";
import { statusWords } from "../editor/linkChips";
import { groupChoices, GroupedList, ListOption, type Indexed } from "../GroupedList";
import { MenuList } from "../Menu";
import { useSearchAsTyped } from "../search/searchAsTyped";
import { useLoad } from "../useLoad";
import { cardPosition, type CardPlace } from "./LinkCard";
import { type Viewport, windowViewport } from "../ui/AnchoredPopover";
import { linkText, loadPickerRows, textRefused, writeLink, type PickerRow } from "./pickerRows";

export interface LinkPickerProps {
  readonly vault: VaultId;
  /** The note the link is written in (a task title's: the task's note). */
  readonly from: NotePath;
  /** Where the picker goes: below the selection. */
  readonly anchor: CardAnchor;
  /** The selected text, which becomes the link's text; "" for none. */
  readonly text: string;
  /** In a drawn table cell no text is written (R-3.6.98, §Q11). */
  readonly inTableCell: boolean;
  /** The selection is on a link: "Change link…" and "Remove link" come first. */
  readonly onLink: boolean;
  /** The core's text of the link picked, to put in place of the selection. */
  readonly onInsert: (link: string) => void;
  /** "Remove link": the link's text stays. */
  readonly onRemove: () => void;
  /** Closed without a link: `refocus` when focus goes back to the text (Escape). */
  readonly onClose: (refocus: boolean) => void;
}

/** What a row is called in the list. */
function rowKey(row: PickerRow): string {
  switch (row.kind) {
    case "note":
    case "project":
      return `${row.kind}:${row.path}`;
    case "heading":
      return `heading:${row.path}#${row.heading}`;
    case "task":
      return `task:${row.task.path}:${String(row.task.line)}`;
    case "create":
      return "create";
    case "web":
      return "web";
  }
}

/** The most the picker takes: its field, its list (CSS `.link-picker__list`, at most 360px) and a note. */
const PICKER_HEIGHT = 440;
/** The most the "Change link… / Remove link" menu takes: two row-menu items. */
const MENU_HEIGHT = 96;

/** Where the picker, or the menu on a link, goes: below the anchor unless its own height fits only above. */
export function pickerPlace(mode: "menu" | "pick", anchor: CardAnchor, viewport: Viewport): CardPlace {
  return cardPosition(anchor, viewport, mode === "menu" ? MENU_HEIGHT : PICKER_HEIGHT);
}

export function LinkPicker(props: LinkPickerProps) {
  const [mode, setMode] = useState<"menu" | "pick">(props.onLink ? "menu" : "pick");
  const chosen = useRef(false);
  const t = useT();
  const place = pickerPlace(mode, props.anchor, windowViewport());
  if (mode === "menu") {
    return createPortal(
      <MenuList
        label={t("format.link")}
        className="row-menu__list link-picker__menu"
        itemClassName="row-menu__item"
        style={place}
        items={[
          {
            key: "change",
            label: t("link.picker.change"),
            onSelect: () => {
              chosen.current = true;
              setMode("pick");
            },
          },
          {
            key: "remove",
            label: t("link.picker.remove"),
            onSelect: () => {
              chosen.current = true;
              props.onRemove();
            },
          },
        ]}
        onClose={(refocus) => {
          // A choice closes the menu first, then runs: only a menu left without one closes the picker.
          chosen.current = false;
          queueMicrotask(() => {
            if (!chosen.current) props.onClose(refocus);
          });
        }}
      />,
      document.body,
    );
  }
  return createPortal(<Picker {...props} place={place} />, document.body);
}

function Picker({ vault, from, text, inTableCell, onInsert, onClose, place }: LinkPickerProps & { readonly place: CardPlace }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const { revision, bump } = useAppState();
  const listId = useId();
  const noteId = useId();
  const root = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  // The selection, when it can be a link's text, is what is searched first (assumed 2026-11-30).
  const [query, setQuery] = useState(/[\r\n]/u.test(text) ? "" : text.trim());
  const [active, setActive] = useState(0);
  const [failed, setFailed] = useState<CoreError | null>(null);
  const [busy, setBusy] = useState(false);
  const enterPending = useRef(false);
  const asTyped = useSearchAsTyped(query.trim());
  const settled = asTyped.settled;
  const own = inTableCell ? null : linkText(text);
  const refused = useLoad(() => textRefused(core, vault, from, own), [core, vault, from, own]);
  const badText = refused.status === "ready" && refused.value;
  const loaded = useLoad(() => loadPickerRows(core, vault, settled, intl.locale).then((rows) => ({ key: settled, rows })), [core, vault, settled, intl.locale, revision]);
  const rows = loaded.status === "ready" ? loaded.value.rows : [];
  const searching = settled !== query.trim() || loaded.status !== "ready" || loaded.value.key !== settled;
  // The picker's search has answered: the next text may be searched (../search/searchAsTyped.ts).
  const searched = loaded.status !== "loading" && (loaded.status !== "ready" || loaded.value.key === settled);
  const tellSearched = asTyped.answered;
  useEffect(() => {
    tellSearched(searched);
  }, [tellSearched, searched]);
  const selected = Math.min(active, Math.max(rows.length - 1, 0));
  const current = rows[selected];
  const optionId = (i: number) => `${listId}-${String(i)}`;

  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);

  const pick = (row: PickerRow | undefined) => {
    if (row === undefined || badText || busy) return;
    setBusy(true);
    setFailed(null);
    writeLink(core, vault, from, row, own, inTableCell).then(
      (link) => {
        // A note made or a task given an id changed the vault.
        if (row.kind === "create" || (row.kind === "task" && row.task.id === null)) bump();
        onInsert(link);
      },
      (raw: unknown) => {
        setFailed(toCoreError(raw));
        setBusy(false);
      },
    );
  };
  // Enter pressed before the typed text's rows came: the row selected then is picked once they do.
  useEffect(() => {
    if (!enterPending.current || searching) return;
    enterPending.current = false;
    pick(current);
  });

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    // The picker's keys are its own: never the list's, the row's or the app's shortcuts.
    event.stopPropagation();
    const next = arrowStep(event.key, selected, rows.length);
    if (next !== null) {
      event.preventDefault();
      setActive(next);
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (searching) enterPending.current = true;
      else pick(current);
    } else if (event.key === "Escape" || event.key === "Tab") {
      // Tab too: the picker holds only its field, so focus would leave it for nowhere useful;
      // it goes back to the text, as on Escape, and nothing is written.
      event.preventDefault();
      onClose(true);
    } else if (event.key.toLowerCase() === "k" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
    }
  };

  const groups = groupChoices(rows, [
    { key: "notes", label: t("nav.notes"), test: (r) => r.kind === "note" },
    { key: "projects", label: t("nav.projects"), test: (r) => r.kind === "project" },
    { key: "headings", label: t("link.picker.headings"), test: (r) => r.kind === "heading" },
    { key: "tasks", label: t("sidebar.tasks"), test: (r) => r.kind === "task" },
  ]);
  const lastAt = rows.findIndex((r) => r.kind === "create" || r.kind === "web");
  const lastRow = rows[lastAt];
  const option = ({ c, i }: Indexed<PickerRow>) => (
    <ListOption
      key={rowKey(c)}
      id={optionId(i)}
      selected={i === selected}
      className={`palette__option${c.kind === "create" || c.kind === "web" ? " palette__option--search" : " palette__option--hit"}`}
      onPick={() => {
        pick(c);
      }}
    >
      <PickerRowView row={c} />
    </ListOption>
  );
  const notes = [badText ? t("link.picker.badText") : null, inTableCell ? t("link.picker.tableCell") : null].filter((n) => n !== null);

  return (
    <div
      ref={root}
      className="link-picker"
      role="dialog"
      aria-label={t("link.picker.title")}
      style={place}
      // A press inside (its padding, a group's label, a note, an error) keeps the field focused:
      // only a click outside closes the picker (R-3.6.98).
      onMouseDown={(event) => {
        if (event.target !== input.current) event.preventDefault();
      }}
      onBlur={(event) => {
        // Focus went elsewhere (a click outside): the picker goes, leaving focus where it went.
        if (!(event.relatedTarget instanceof Node && root.current?.contains(event.relatedTarget) === true)) onClose(false);
      }}
    >
      <input
        ref={input}
        className="palette__input link-picker__input"
        type="text"
        role="combobox"
        aria-expanded="true"
        aria-autocomplete="list"
        aria-controls={listId}
        aria-activedescendant={current === undefined ? undefined : optionId(selected)}
        aria-label={t("link.picker.title")}
        aria-describedby={notes.length > 0 ? noteId : undefined}
        placeholder={t("link.picker.placeholder")}
        autoComplete="off"
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setActive(0);
          enterPending.current = false;
        }}
        onKeyDown={onKeyDown}
      />
      {notes.length > 0 && (
        <p id={noteId} className={`link-picker__note${badText ? " link-picker__note--refused" : ""}`}>
          {notes.join(" ")}
        </p>
      )}
      <GroupedList
        id={listId}
        label={t("link.picker.title")}
        className="palette__list link-picker__list"
        groups={groups}
        option={option}
        before={
          <>
            {failed !== null && <CoreErrorMessage error={failed} />}
            {loaded.status === "error" && <CoreErrorMessage error={loaded.error} />}
            {!searching && rows.length === 0 && <p className="palette__empty">{t("link.picker.nothing")}</p>}
          </>
        }
        last={lastRow === undefined ? undefined : option({ c: lastRow, i: lastAt })}
      />
    </div>
  );
}

/** A row's words: a note's title and path, a task's state and title, "Create note “…”", "Link to …". */
function PickerRowView({ row }: { readonly row: PickerRow }) {
  const t = useT();
  switch (row.kind) {
    case "note":
    case "project":
      return (
        <>
          <span className="palette__hit-title">{row.title}</span>
          <span className="palette__hit-path">{row.path}</span>
        </>
      );
    case "heading":
      return (
        <>
          <span className="palette__hit-title">{row.heading}</span>
          <span className="palette__hit-path">{row.path}</span>
        </>
      );
    case "task": {
      // Its state in words after the title, as a chip's name says it (R-3.6.96): the box is drawn only.
      const state = statusWords(row.status, t).map((word) => `, ${word}`).join("");
      return (
        <>
          <span className="palette__hit-title link-picker__task">
            <span className={`cm-link-chip__check cm-link-chip__check--${row.status}`} aria-hidden="true" />
            {row.title}
            {state !== "" && <span className="visually-hidden">{state}</span>}
          </span>
          <span className="palette__hit-path">{row.task.path}</span>
        </>
      );
    }
    case "create":
      return <span className="palette__search-text">{t("link.picker.create", { title: row.title })}</span>;
    case "web":
      return <span className="palette__search-text">{t("link.picker.web", { address: row.address })}</span>;
  }
}
