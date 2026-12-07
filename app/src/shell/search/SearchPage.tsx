// SPDX-License-Identifier: AGPL-3.0-or-later
// The search page (R-3.6.55): a field that searches as you type through ranked search (R-3.2.29),
// hits grouped Notes, Tasks and Files (PDF pages, R-3.2.48) with their snippets and matched words, filters for kind, vault (when
// several are open), folder or project and To do · Done · All, and "Save as view". Query terms
// typed in the field filter the hits in the core; the UI parses neither the query nor markdown.
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { paneScopedId, usePane } from "../layout/pane";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { ProjectStatus, RankedHit, SearchResult, SearchScope, StatusChoice, TaskRow, VaultId, VaultScope } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { replaceRoute } from "../../routing/useRoute";
import { useAppState, useInVault } from "../AppState";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { ERROR_MESSAGES } from "../errors";
import { EmptyState } from "../EmptyState";
import { GLYPHS } from "../format";
import { NameDialog } from "../notes/NotesDialogs";
import { rememberedStatus, rememberStatus } from "../tasks/statusMemory";
import { StatusToggle } from "../tasks/StatusToggle";
import { TaskList } from "../tasks/TaskList";
import { useToast } from "../Toast";
import { useLoad, type Load } from "../useLoad";
import { Highlighted } from "./highlight";
import { isClosed, shownStatus } from "../notes/projectFilter";
import { ProjectStatusLabel } from "../notes/ProjectStatus";
import { isWithin } from "../notes/tree";
import { answer, answered, useSearchAsTyped } from "./searchAsTyped";
import { pdfsRead, useSearchStatus } from "../views/SearchSetting";

/** A PDF hit (R-3.2.48): a PDF mark, the file's name opening its best page, the page, the snippet, and its other matching pages behind "and N more pages". */
export function FileHit({ hit, place }: { readonly hit: RankedHit; readonly place: React.ReactNode }) {
  const t = useT();
  const intl = useIntl();
  const inVault = useInVault();
  const [open, setOpen] = useState(false);
  const pageOf = (page: number) => formatHash({ section: "notes", path: hit.path, page, ...inVault(hit.vault) });
  const best = hit.page ?? 1;
  return (
    <li className="search-hit search-hit--file">
      <a className="search-hit__title" href={pageOf(best)}>
        <span className="search-hit__kind" aria-hidden="true">
          {t("search.pdf")}
        </span>
        {hit.title}
      </a>
      <p className="search-hit__page">{t("search.page", { page: intl.formatNumber(best) })}</p>
      <p className="search-hit__snippet">
        <Highlighted snippet={hit.snippet} highlights={hit.highlights} />
      </p>
      <p className="search-hit__path">{place}</p>
      {hit.more_pages.length > 0 && (
        <>
          <button
            type="button"
            className="button search-hit__more"
            aria-expanded={open}
            onClick={() => {
              setOpen(!open);
            }}
          >
            {t("search.morePages", { count: hit.more_pages.length })}
          </button>
          {open && (
            <ul className="search-hit__pages" aria-label={t("search.otherPages", { name: hit.title })}>
              {hit.more_pages.map((page) => (
                <li key={page}>
                  <a href={pageOf(page)}>{t("search.page", { page: intl.formatNumber(page) })}</a>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
    </li>
  );
}

/** How many hits the page asks for. */
export const SEARCH_LIMIT = 50;
/** The search field's id in the first pane; another pane's has its suffix (paneScopedId). */
export const SEARCH_FIELD_ID = "search-page-field";
/** What the status choice is remembered by on this device (R-3.6.45). */
const STATUS_KEY = "search";

const KINDS: readonly (readonly [SearchScope, MessageKey])[] = [
  ["all", "search.kind.all"],
  ["notes", "search.kind.notes"],
  ["tasks", "search.kind.tasks"],
  ["files", "search.kind.files"],
];

/** The folder or project filter: none, a project's key or a folder's path. */
type Place = { readonly kind: "anywhere" } | { readonly kind: "project"; readonly key: string } | { readonly kind: "folder"; readonly path: string };

const placeValue = (place: Place) => (place.kind === "anywhere" ? "" : place.kind === "project" ? `p:${place.key}` : `f:${place.path}`);
function placeOf(value: string): Place {
  if (value.startsWith("p:")) return { kind: "project", key: value.slice(2) };
  if (value.startsWith("f:")) return { kind: "folder", path: value.slice(2) };
  return { kind: "anywhere" };
}

/** Keeps the field's text in the address (`#/search?q=…`) without a history entry per key. */
function writeAddress(text: string): void {
  replaceRoute(text === "" ? { section: "search" } : { section: "search", q: text });
}

export function SearchPage({ q, onNavigate }: { readonly q?: string | undefined; readonly onNavigate: (hash: string) => void }) {
  const t = useT();
  const pane = usePane();
  const headingId = pane.headingId;
  const intl = useIntl();
  const core = useCore();
  const toast = useToast();
  const app = useAppState();
  const { vaults, revision, bump } = app;
  const inVault = useInVault();
  const several = (vaults?.length ?? 0) > 1;
  const ids = { kind: useId(), vault: useId(), place: useId(), notes: useId(), tasks: useId(), files: useId() };

  const [text, setText] = useState(q ?? "");
  const asTyped = useSearchAsTyped(text.trim());
  const words = asTyped.settled;
  // The address can change from elsewhere (the sidebar's field, going back): the field follows
  // it. What the page wrote itself (`words`, trimmed) comes back as `q` too and leaves the field.
  const [seen, setSeen] = useState(q);
  if (seen !== q) {
    setSeen(q);
    if ((q ?? "") !== words && (q ?? "") !== text) setText(q ?? "");
  }
  const [kind, setKind] = useState<SearchScope>("all");
  // The Vault field starts at the vault chosen in the vault menu (R-3.6.149, assumed 2026-12-07).
  const [vaultId, setVaultId] = useState<VaultId | "">(() => app.chosen?.id ?? "");
  const [place, setPlace] = useState<Place>({ kind: "anywhere" });
  const [status, setStatus] = useState<StatusChoice>(() => rememberedStatus(STATUS_KEY));
  const [saving, setSaving] = useState(false);
  // "Bookmark it" in Save as view (R-3.6.105): ticked when started from "Bookmark this search".
  const [bookmarkIt, setBookmarkIt] = useState(false);
  const [saveError, setSaveError] = useState<MessageKey | CoreError | null>(null);
  const field = useRef<HTMLInputElement>(null);

  // Only the active pane's page owns the address and the focus (R-3.6.107, R-3.6.110): a search
  // drawn in the other pane of a split (restored, or widened from narrow) neither moves the
  // active tab to the search nor takes the focus, which would make its own pane active.
  // The focus is taken once, as the page opens; a pane made active later is the user's own click
  // or key, which places the focus itself.
  const active = pane.active;
  const [focusOnOpen] = useState(active);
  useEffect(() => {
    if (focusOnOpen) field.current?.focus();
  }, [focusOnOpen]);

  useEffect(() => {
    if (active) writeAddress(words);
  }, [words, active]);

  const scope = useMemo<VaultScope>(() => (several && vaultId !== "" ? { kind: "vault", vault: vaultId } : app.scope), [several, vaultId, app.scope]);
  const scopeKey = JSON.stringify(scope);
  const inScope = useMemo(() => (vaults ?? []).filter((v) => scope.kind === "all" || v.id === scope.vault), [vaults, scope]);
  const projects = useLoad(() => core.listProjects(scope), [core, scopeKey, revision]);
  const folders = useLoad(
    () => Promise.all(inScope.map((v) => core.listFolders(v.id))).then((lists) => [...new Set(lists.flat().map((f) => f.path))].filter((p) => p !== "").sort()),
    [core, inScope, revision],
  );

  // PDFs read since the search ran make it run again (R-3.2.48: searchable as each one is read;
  // R-3.6.55): the status the "Still reading PDFs" line polls counts the pages taken in, so the
  // hits follow it, not only changes to the notes. The first status is no change, and neither is
  // the status of another scope: after the Vault field changes, the old scope's status stays until
  // the new one arrives, and the scope's change has already run the search.
  const { statuses } = useSearchStatus(inScope.map((v) => v.id));
  const scopeVaults = inScope.map((v) => v.id).join("\n");
  const progress =
    statuses === null || [...new Set(statuses.map((s) => s.vault))].join("\n") !== scopeVaults
      ? null
      : statuses.map((s) => `${s.vault}:${String(s.pdfs.pages)}:${String(pdfsRead(s.pdfs))}`).join("\n");
  const [pdfSeen, setPdfSeen] = useState(progress);
  const [pdfRound, setPdfRound] = useState(0);
  if (progress !== pdfSeen) {
    setPdfSeen(progress);
    if (pdfSeen !== null && progress !== null) setPdfRound((n) => n + 1);
  }

  const loaded = useLoad(
    () =>
      answer(
        words,
        words === ""
          ? Promise.resolve(null)
          : core.search(scope, {
              text: words,
              kind,
              status: kind === "notes" || kind === "files" ? null : status,
              folder: place.kind === "folder" ? place.path : null,
              project: place.kind === "project" ? place.key : null,
              limit: SEARCH_LIMIT,
              locale: intl.locale,
            }),
      ),
    [core, scopeKey, words, kind, status, placeValue(place), intl.locale, revision, pdfRound],
  );
  const result = useMemo<Load<SearchResult | null>>(
    () => (loaded.status !== "ready" ? loaded : loaded.value.ok ? { status: "ready", value: loaded.value.value } : { status: "error", error: loaded.value.error }),
    [loaded],
  );

  // The page's search has answered the text it searches now (a reload keeps the earlier answer
  // until the new one arrives): the next text may be searched (./searchAsTyped.ts).
  const searched = answered(loaded, words);
  const tellSearched = asTyped.answered;
  useEffect(() => {
    tellSearched(searched);
  }, [tellSearched, searched]);

  const { hits, noteHits, taskHits, taskRows, fileHits } = useMemo(() => {
    const all = result.status === "ready" && result.value !== null ? result.value.hits : [];
    const tasks = all.filter((h): h is RankedHit & { task: TaskRow } => h.kind === "task" && h.task !== null);
    return { hits: all, noteHits: all.filter((h) => h.kind === "note"), taskHits: tasks, taskRows: tasks.map((h) => h.task), fileHits: all.filter((h) => h.kind === "file") };
  }, [result]);
  // While PDFs are still being read, hits may be missing: one quiet line says so (R-3.6.55, R-3.2.48).
  const reading = (statuses ?? []).filter((s) => s.scanning || pdfsRead(s.pdfs) < s.pdfs.total);
  const readingCount = reading.reduce((n, s) => ({ read: n.read + pdfsRead(s.pdfs), total: n.total + s.pdfs.total }), { read: 0, total: 0 });
  const vaultName = (id: string) => vaults?.find((v) => v.id === id)?.name ?? id;
  // R-3.6.60: a hit in a done or archived project is labelled so; search finds them all.
  const closedOf = useMemo(() => {
    const all = projects.status === "ready" ? projects.value : [];
    const closed = all.map((p) => ({ p, status: shownStatus(p, all) })).filter((c) => isClosed(c.status));
    return {
      note: (vault: string, path: string): ProjectStatus | null =>
        closed.filter((c) => c.p.vault === vault && isWithin(path, c.p.folder)).sort((a, b) => b.p.folder.length - a.p.folder.length)[0]?.status ?? null,
      task: (row: TaskRow): ProjectStatus | null => (row.project === null ? null : (closed.find((c) => c.p.vault === row.vault && c.p.key === row.project?.key)?.status ?? null)),
    };
  }, [projects]);
  /** Where a note's or a file's hit is: its vault (when several), its path, and "Done" or "Archived" in a closed project (R-3.6.60). */
  const whereOf = (hit: { readonly vault: string; readonly path: string }) => {
    const closed = closedOf.note(hit.vault, hit.path);
    return (
      <>
        {several && (
          <>
            {vaultName(hit.vault)}
            {GLYPHS.separator}
          </>
        )}
        {hit.path}
        {closed !== null && (
          <>
            {" "}
            <ProjectStatusLabel status={closed} />
          </>
        )}
      </>
    );
  };
  const settling = words !== text.trim();

  const saveView = (name: string) => {
    const target = scope.kind === "vault" ? scope.vault : app.target?.id;
    if (target === undefined) return;
    setSaveError(null);
    core.applyOps(target, [{ kind: "create_view", name, query: words }]).then(
      (applied) => {
        setSaving(false);
        const created = applied.created;
        // A bookmarked search is its saved view, bookmarked (R-3.6.105, notes-round §Q15 (a)).
        const bookmarked =
          bookmarkIt && created !== null
            ? core.applyOps(target, [{ kind: "bookmark", target: { kind: "note", path: created } }]).then(
                () => undefined,
                (failed: unknown) => {
                  toast({ text: t("bookmarks.failed", { reason: t(ERROR_MESSAGES[toCoreError(failed).code]) }) });
                },
              )
            : Promise.resolve();
        void bookmarked.then(() => {
          bump();
        });
        toast({ text: t("search.viewSaved", { name }) });
        if (created !== null) onNavigate(formatHash({ section: "views", path: created, ...inVault(target) }));
      },
      (raw: unknown) => {
        const error = toCoreError(raw);
        if (error.code === "invalid" && error.field === "query") setSaveError("search.viewInvalid");
        else if (error.code === "conflict") setSaveError("search.viewExists");
        else setSaveError(error);
      },
    );
  };

  return (
    <>
      <header className="section__header">
        <h1 id={headingId} className="section__title">
          {t("search.title")}
        </h1>
      </header>
      <form
        role="search"
        className="search__form"
        onSubmit={(event) => {
          event.preventDefault();
        }}
      >
        <input
          ref={field}
          id={paneScopedId(SEARCH_FIELD_ID, pane)}
          data-search-field=""
          className="capture__input search__field"
          type="search"
          aria-label={t("search.field")}
          placeholder={t("search.placeholder")}
          value={text}
          onChange={(event) => {
            setText(event.target.value);
          }}
        />
      </form>
      <div className="search__filters">
        <div className="segmented segmented--bare" role="radiogroup" aria-label={t("search.kind.label")}>
          {KINDS.map(([choice, key]) => (
            <label key={choice} className="segmented__option">
              <input
                type="radio"
                name={ids.kind}
                value={choice}
                checked={kind === choice}
                onChange={() => {
                  setKind(choice);
                }}
              />
              <span>{t(key)}</span>
            </label>
          ))}
        </div>
        {several && (
          <label className="search__filter">
            <span>{t("search.vault")}</span>
            <select
              value={vaultId}
              onChange={(event) => {
                setVaultId(event.target.value as VaultId | "");
                setPlace({ kind: "anywhere" });
              }}
            >
              <option value="">{t("search.allVaults")}</option>
              {(vaults ?? []).map((v) => (
                <option key={v.id} value={v.id}>
                  {v.name}
                </option>
              ))}
            </select>
          </label>
        )}
        <label className="search__filter">
          <span>{t("search.place")}</span>
          <select
            value={placeValue(place)}
            onChange={(event) => {
              setPlace(placeOf(event.target.value));
            }}
          >
            <option value="">{t("search.anywhere")}</option>
            {projects.status === "ready" && projects.value.length > 0 && (
              <optgroup label={t("nav.projects")}>
                {[...new Map(projects.value.map((p) => [p.key, p])).values()].map((p) => (
                  <option key={p.key} value={`p:${p.key}`}>
                    {p.title}
                  </option>
                ))}
              </optgroup>
            )}
            {folders.status === "ready" && folders.value.length > 0 && (
              <optgroup label={t("search.folders")}>
                {folders.value.map((path) => (
                  <option key={path} value={`f:${path}`}>
                    {path}
                  </option>
                ))}
              </optgroup>
            )}
          </select>
        </label>
        {kind !== "notes" && kind !== "files" && (
          <StatusToggle
            value={status}
            onChange={(next) => {
              setStatus(next);
              rememberStatus(STATUS_KEY, next);
            }}
          />
        )}
        <button
          type="button"
          className="button search__save"
          disabled={words === "" || app.target === null}
          onClick={() => {
            setSaveError(null);
            setBookmarkIt(false);
            setSaving(true);
          }}
        >
          {t("search.saveView")}
        </button>
        <button
          type="button"
          className="button search__save"
          disabled={words === "" || app.target === null}
          onClick={() => {
            setSaveError(null);
            setBookmarkIt(true);
            setSaving(true);
          }}
        >
          {t("bookmarks.thisSearch")}
        </button>
      </div>
      {reading.length > 0 && words !== "" && (
        <p className="search__reading">
          <a href={formatHash({ section: "settings" })}>{t("search.reading", { read: intl.formatNumber(readingCount.read), total: intl.formatNumber(readingCount.total) })}</a>
        </p>
      )}
      <div className="search__results" aria-busy={settling || result.status === "loading"}>
        {words === "" ? (
          <EmptyState title={t("search.emptyTitle")} body={t("search.emptyBody")} />
        ) : result.status === "error" ? (
          <CoreErrorMessage error={result.error} />
        ) : result.status === "ready" && result.value !== null && hits.length === 0 ? (
          <p className="section__status" role="status">
            {result.value.words.length === 0
              ? t("search.noHitsFiltered")
              : t("search.noHits", { words: intl.formatList(result.value.words.map((word) => t("search.word", { word })), { type: "conjunction" }) })}
          </p>
        ) : (
          <>
            {noteHits.length > 0 && (
              <section className="search__group" aria-labelledby={ids.notes}>
                <h2 id={ids.notes} className="search__group-title">
                  {t("nav.notes")}
                </h2>
                <ul className="search__hits">
                  {noteHits.map((hit) => (
                    <li key={`${hit.vault}:${hit.path}`} className="search-hit">
                      <a className="search-hit__title" href={formatHash({ section: "notes", path: hit.path, line: hit.line, ...inVault(hit.vault) })}>
                        {hit.title}
                      </a>
                      <p className="search-hit__snippet">
                        <Highlighted snippet={hit.snippet} highlights={hit.highlights} />
                      </p>
                      <p className="search-hit__path">
                        {whereOf(hit)}
                      </p>
                    </li>
                  ))}
                </ul>
              </section>
            )}
            {taskRows.length > 0 && (
              <section className="search__group" aria-labelledby={ids.tasks}>
                <h2 id={ids.tasks} className="search__group-title">
                  {t("sidebar.tasks")}
                </h2>
                <TaskList
                  rows={taskRows}
                  label={t("sidebar.tasks")}
                  // Ranked hits keep their order: a subtask is named by its parent, not nested (R-3.6.67).
                  nest={false}
                  below={(row, i) => {
                    const hit = taskHits[i];
                    const closed = closedOf.task(row);
                    return (
                      <>
                        {closed !== null && (
                          <p className="search-hit__project">
                            <ProjectStatusLabel status={closed} />
                          </p>
                        )}
                        {hit === undefined || hit.snippet === "" ? null : (
                          <p className="search-hit__snippet search-hit__snippet--task">
                            <Highlighted snippet={hit.snippet} highlights={hit.highlights} />
                          </p>
                        )}
                      </>
                    );
                  }}
                />
              </section>
            )}
            {fileHits.length > 0 && (
              <section className="search__group" aria-labelledby={ids.files}>
                <h2 id={ids.files} className="search__group-title">
                  {t("search.kind.files")}
                </h2>
                <ul className="search__hits">
                  {fileHits.map((hit) => (
                    <FileHit
                      key={`${hit.vault}:${hit.path}`}
                      hit={hit}
                      place={whereOf(hit)}
                    />
                  ))}
                </ul>
              </section>
            )}
            {result.status === "ready" && result.value !== null && result.value.total > hits.length && (
              <p className="section__status">{t("search.more", { shown: hits.length, total: result.value.total })}</p>
            )}
          </>
        )}
      </div>
      {saving && (
        <NameDialog
          title={t("search.saveViewTitle")}
          onClose={() => {
            setSaving(false);
          }}
          onSave={saveView}
        >
          <p className="dialog__note">{t("search.saveViewNote", { query: words })}</p>
          <label className="dialog__check">
            <input
              type="checkbox"
              checked={bookmarkIt}
              onChange={(event) => {
                setBookmarkIt(event.target.checked);
              }}
            />
            {t("search.bookmarkIt")}
          </label>
          {saveError !== null &&
            (typeof saveError === "string" ? (
              <p className="dialog__note dialog__note--error" role="alert">
                {t(saveError)}
              </p>
            ) : (
              <CoreErrorMessage error={saveError} />
            ))}
        </NameDialog>
      )}
    </>
  );
}
