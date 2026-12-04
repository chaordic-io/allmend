// SPDX-License-Identifier: AGPL-3.0-or-later
// A note's History (R-3.6.112; docs/proposals/version-history.md step 2): its versions newest
// first, as far as history keeps them, one entry per author's sitting that opens to its changes
// (§Q-a 2 (a)); each version opens read-only, compares with the current text, and restores
// after asking (§Q-a 3 (a)). Every word comes from the catalogue; the core groups and words
// nothing in English.
import { useEffect, useId, useRef, useState, type Ref } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { NotePath, NoteVersion, NoteVersions, VaultId, VersionGroup } from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { useAgents } from "../agents/SharedAgents";
import { colorsByName } from "../agents/agents";
import { useRevision } from "../AppState";
import { useEventWords } from "../changes/ChangesView";
import { ActorName, EventLines, opText, type EventWords } from "../changes/describe";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { formatInstant } from "../format";
import { useLoad } from "../useLoad";
import { VersionDialog } from "./VersionDialog";

/** The panel lists this many versions at first, and this many more each time older ones are asked for. */
export const VERSIONS_PAGE = 100;

/** What a version did, in a sentence: a restore names the version it brought back, an undo says so, else what it did to the note. */
export function useVersionText(): (v: NoteVersion) => string {
  const t = useT();
  const intl = useIntl();
  const { preference } = useDateFormat();
  return (v) => {
    if (v.restores !== null) return v.restores_at === null ? t("history.restoredEarlier") : t("history.restoredFrom", { time: formatInstant(intl, v.restores_at, preference) });
    if (v.undoes !== null) return t("history.undid");
    return opText(t, v.op, v.from ?? v.path);
  };
}

/** One version's line: its time, what it did, its task lines, and View. */
function VersionLine({ version, words, onView }: { readonly version: NoteVersion; readonly words: EventWords; readonly onView: (v: NoteVersion) => void }) {
  const t = useT();
  const intl = useIntl();
  const { preference } = useDateFormat();
  const describe = useVersionText();
  const time = formatInstant(intl, version.at, preference);
  return (
    <>
      <p className="history__line">
        <time dateTime={version.at}>{time}</time> <span>{describe(version)}</span>
        {version.current && <span className="badge">{t("history.current")}</span>}
      </p>
      {version.merged > 1 && <p className="history__note">{t("history.mergedDay", { count: version.merged })}</p>}
      <EventLines events={version.events} words={words} />
      {version.available ? (
        <button
          type="button"
          className="button"
          aria-label={t("history.viewThis", { time })}
          onClick={() => {
            onView(version);
          }}
        >
          {t("history.view")}
        </button>
      ) : (
        <p className="history__note">{t("history.unavailable")}</p>
      )}
    </>
  );
}

/** One entry: an author's sitting, its newest version shown, the others behind "Show N changes"; with `itemRef`, it can take focus. */
function Entry({
  group,
  words,
  onView,
  itemRef,
}: {
  readonly group: VersionGroup;
  readonly words: EventWords;
  readonly onView: (v: NoteVersion) => void;
  readonly itemRef?: Ref<HTMLLIElement> | undefined;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const listId = useId();
  const [newest, ...older] = group.versions;
  if (newest === undefined) return null;
  return (
    <li className="history__entry" ref={itemRef} tabIndex={itemRef === undefined ? undefined : -1}>
      <p className="history__who">
        <ActorName actor={group.actor} />
      </p>
      <VersionLine version={newest} words={words} onView={onView} />
      {older.length > 0 && (
        <button
          type="button"
          className="button button--small"
          aria-expanded={open}
          aria-controls={open ? listId : undefined}
          onClick={() => {
            setOpen((o) => !o);
          }}
        >
          {open ? t("history.hideChanges") : t("history.showChanges", { count: older.length })}
        </button>
      )}
      {open && (
        <ol id={listId} className="history__older">
          {older.map((v) => (
            <li key={v.change}>
              <VersionLine version={v} words={words} onView={onView} />
            </li>
          ))}
        </ol>
      )}
    </li>
  );
}

/**
 * The History panel of the note at `path` (R-3.6.112): a labelled region beside the note; its
 * heading takes focus when it opens, Escape or Close closes it and gives focus back to where it
 * was opened from (`onClose`).
 */
export function HistoryPanel({ vault, path, title, onClose }: { readonly vault: VaultId; readonly path: NotePath; readonly title: string; readonly onClose: () => void }) {
  const t = useT();
  const core = useCore();
  const agents = useAgents();
  const words = useEventWords(colorsByName(agents.status === "ready" ? agents.value.filter((a) => a.vault === vault) : []));
  const headingId = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  const [pages, setPages] = useState(1);
  const [viewing, setViewing] = useState<NoteVersion | null>(null);
  const historyRev = useRevision("history");
  const versions = useLoad(() => core.noteVersions(vault, path, pages * VERSIONS_PAGE), [core, vault, path, pages, historyRev]);
  // "Show older versions": the list it was pressed on, and where the entries it brings start.
  const olderFrom = useRef<NoteVersions | null>(null);
  const [shownBefore, setShownBefore] = useState<number | null>(null);
  const firstNew = useRef<HTMLLIElement>(null);

  useEffect(() => {
    heading.current?.focus();
  }, []);

  useEffect(() => {
    if (olderFrom.current === null || versions.status !== "ready" || versions.value === olderFrom.current) return;
    olderFrom.current = null;
    // The last page removes the button that had focus: focus goes on to the first entry it
    // brought (else the heading), not to the top of the page (WCAG 2.4.3).
    const lost = document.activeElement === null || document.activeElement === document.body;
    if (!versions.value.more && lost) (firstNew.current ?? heading.current)?.focus();
  }, [versions]);

  return (
    <aside
      className="history"
      aria-labelledby={headingId}
      onKeyDown={(event) => {
        if (event.key === "Escape" && viewing === null) {
          event.preventDefault();
          onClose();
        }
      }}
    >
      <div className="history__head">
        <h2 id={headingId} ref={heading} tabIndex={-1} className="note__side-title">
          {t("history.title", { title })}
        </h2>
        <button type="button" className="button button--small" onClick={onClose}>
          {t("history.close")}
        </button>
      </div>
      {versions.status === "loading" && <p className="section__status">{t("list.loading")}</p>}
      {versions.status === "error" &&
        (versions.error.code === "notFound" ? <p className="detail__empty">{t("history.none")}</p> : <CoreErrorMessage error={versions.error} />)}
      {versions.status === "ready" && (
        <>
          <ol className="history__list">
            {versions.value.groups.map((group, i) => (
              <Entry key={group.versions[0]?.change ?? group.end} group={group} words={words} onView={setViewing} itemRef={i === shownBefore ? firstNew : undefined} />
            ))}
          </ol>
          {versions.value.more && (
            <button
              type="button"
              className="button"
              onClick={() => {
                olderFrom.current = versions.value;
                setShownBefore(versions.value.groups.length);
                setPages(pages + 1);
              }}
            >
              {t("history.showOlder")}
            </button>
          )}
        </>
      )}
      {viewing !== null && (
        <VersionDialog
          vault={vault}
          path={path}
          version={viewing}
          onClose={() => {
            setViewing(null);
          }}
        />
      )}
    </aside>
  );
}
