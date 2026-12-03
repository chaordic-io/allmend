// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings, "Search" (R-3.6.135; R-3.2.48): per mounted vault, what the search index holds and
// how far its PDFs were read on this device, the PDFs not fully read (each opens at its first
// skipped page) and "Read PDFs again" with a confirmation. PDFs are always read, as notes and
// tasks are (§Q8 (b), product owner 2026-12-02): there is no switch. While PDFs are being read it
// looks again every few seconds.
import { useEffect, useId, useRef, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { PdfNotRead, PdfSkipReason, PdfStatus, SearchIndexStatus, VaultId, VaultSummary } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { ChoiceDialog } from "../notes/NotesDialogs";

/** How often the section and the search page's line look again while PDFs are read (ms). */
export const PDF_PROGRESS_MS = 2000;

/** PDFs read to their end, or found unreadable: what "140 of 212 read" counts (the core's count). */
export function pdfsRead(p: PdfStatus): number {
  return p.read;
}

/** Whether any PDF is still to read: the scan has work, so the status is looked at again. */
export const pdfsPending = (statuses: readonly SearchIndexStatus[]) => statuses.some((s) => s.scanning || pdfsRead(s.pdfs) < s.pdfs.total);

/**
 * The search status of `vaults` (the scope's), read again on every change and, while PDFs are
 * still to read, every {@link PDF_PROGRESS_MS}.
 */
export function useSearchStatus(vaults: readonly VaultId[] | "all"): { readonly statuses: readonly SearchIndexStatus[] | null; readonly reload: () => void } {
  const core = useCore();
  const intl = useIntl();
  const { revision } = useAppState();
  const [statuses, setStatuses] = useState<readonly SearchIndexStatus[] | null>(null);
  const [tick, setTick] = useState(0);
  // Whether the last status read had PDFs still to read: a failed read then tries again on time.
  const pending = useRef(false);
  const key = vaults === "all" ? "all" : vaults.join("\n");
  useEffect(() => {
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const again = () => {
      timer = setTimeout(() => {
        setTick((n) => n + 1);
      }, PDF_PROGRESS_MS);
    };
    const asked =
      vaults === "all" ? core.searchStatus({ kind: "all" }, intl.locale) : Promise.all(vaults.map((vault) => core.searchStatus({ kind: "vault", vault }, intl.locale))).then((all) => all.flat());
    asked.then(
      (next) => {
        if (!alive) return;
        setStatuses(next);
        pending.current = pdfsPending(next);
        if (pending.current) again();
      },
      () => {
        // The search works without the status. While PDFs were still to read, it asks again on
        // time (R-3.6.135); otherwise the next change does.
        if (alive && pending.current) again();
      },
    );
    return () => {
      alive = false;
      if (timer !== null) clearTimeout(timer);
    };
    // `vaults` is keyed by its ids.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `key` stands for `vaults`
  }, [core, key, intl.locale, revision, tick]);
  return {
    statuses,
    reload: () => {
      setTick((n) => n + 1);
    },
  };
}

const REASONS: Readonly<Record<PdfSkipReason, MessageKey>> = {
  time: "settings.search.reason.time",
  memory: "settings.search.reason.memory",
  crash: "settings.search.reason.crash",
  "too-much-text": "settings.search.reason.tooMuchText",
};

/** What one PDF not fully read shows: its state, its pages read, its pages skipped and why. */
function NotRead({ vault, file }: { readonly vault: VaultId; readonly file: PdfNotRead }) {
  const t = useT();
  const intl = useIntl();
  const inVault = useInVault();
  const first = file.skipped[0]?.page;
  const states: string[] = [];
  if (file.state === "partial") states.push(t("settings.search.partial", { to: intl.formatNumber(file.read_to), pages: intl.formatNumber(file.pages) }));
  if (file.state === "encrypted") states.push(t("settings.search.encrypted"));
  if (file.state === "unreadable") states.push(t("settings.search.unreadable"));
  if (file.state === "too-large") states.push(t("settings.search.tooLarge"));
  for (const reason of ["time", "memory", "crash", "too-much-text"] as const) {
    const pages = file.skipped.filter((s) => s.reason === reason).map((s) => intl.formatNumber(s.page));
    if (pages.length > 0) states.push(t("settings.search.skipped", { count: pages.length, pages: intl.formatList(pages, { type: "conjunction" }), reason: t(REASONS[reason]) }));
  }
  const name = file.path.slice(file.path.lastIndexOf("/") + 1);
  return (
    <li className="list__row list__row--actions">
      <span className="list__title">{name}</span>
      <span className="list__detail">{states.join(" · ")}</span>
      <a className="button" href={formatHash({ section: "notes", path: file.path, ...(first === undefined ? {} : { page: first }), ...inVault(vault) })} aria-label={t("settings.search.openLabel", { name })}>
        {t("settings.search.open")}
      </a>
    </li>
  );
}

function VaultSearch({ vault, status, onChanged }: { readonly vault: VaultSummary; readonly status: SearchIndexStatus; readonly onChanged: () => void }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const headingId = useId();
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<CoreError | null>(null);
  const pdfs = status.pdfs;
  const read = pdfsRead(pdfs);
  const progress = t("settings.search.pdfProgress", { read: intl.formatNumber(read), total: intl.formatNumber(pdfs.total) });
  const fail = (raw: unknown) => {
    setError(toCoreError(raw));
  };
  return (
    <div className="search-setting">
      <h3 id={headingId} className="agents__subtitle">
        {vault.name}
      </h3>
      <p className="list__detail">{t("settings.search.counts", { notes: status.notes, tasks: status.tasks })}</p>
      {read < pdfs.total ? (
        <div className="search-setting__progress">
          <p className="list__detail">{progress}</p>
          <progress max={pdfs.total} value={read} aria-label={progress} />
        </div>
      ) : (
        <p className="list__detail">{t("settings.search.pdfAll", { total: pdfs.total })}</p>
      )}
      {pdfs.not_read.length > 0 && (
        <>
          <h4 className="search-setting__subtitle">{t("settings.search.notRead")}</h4>
          <ul className="list">
            {pdfs.not_read.map((file) => (
              <NotRead key={file.path} vault={vault.id} file={file} />
            ))}
          </ul>
        </>
      )}
      {pdfs.total > 0 && (
        <button
          type="button"
          className="button"
          onClick={() => {
            setError(null);
            setAsking(true);
          }}
        >
          {t("settings.search.readAgain")}
        </button>
      )}
      {error !== null && <CoreErrorMessage error={error} />}
      {asking && (
        <ChoiceDialog
          title={t("settings.search.readAgainTitle")}
          body={() => <p>{t("settings.search.readAgainBody", { count: pdfs.total })}</p>}
          onClose={() => {
            setAsking(false);
          }}
          action={
            <button
              type="button"
              className="button button--primary"
              onClick={() => {
                setAsking(false);
                core.readPdfsAgain(vault.id).then(onChanged, fail);
              }}
            >
              {t("settings.search.readAgainConfirm")}
            </button>
          }
        />
      )}
    </div>
  );
}

/** "Search": one block per mounted vault (R-3.6.135). */
export function SearchSetting() {
  const t = useT();
  const { vaults } = useAppState();
  const headingId = useId();
  const { statuses, reload } = useSearchStatus("all");
  if (vaults === null || vaults.length === 0) return null;
  return (
    <section className="settings__section" aria-labelledby={headingId} id="settings-search">
      <h2 id={headingId}>{t("settings.search")}</h2>
      {statuses === null ? (
        <p className="detail__empty">{t("list.loading")}</p>
      ) : (
        vaults.map((vault) => {
          const status = statuses.find((s) => s.vault === vault.id);
          return status === undefined ? null : <VaultSearch key={vault.id} vault={vault} status={status} onChanged={reload} />;
        })
      )}
    </section>
  );
}
