// SPDX-License-Identifier: AGPL-3.0-or-later
// The app's updates (R-3.6.168, docs/proposals/auto-update.md): the automatic check (10 s after
// the start, then daily, while "Check for updates automatically" is on), Settings → Updates, and
// the dialog that offers a newer version. Desktop only: without `platform.updates` nothing here
// shows or runs.
import { createContext, useCallback, useContext, useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { useIntl } from "react-intl";
import { toCoreError, type CoreError } from "../../core/errors";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";
import { autoCheck, CHECK_EVERY_MS, FIRST_CHECK_MS, lastChecked, skippedVersion, type UpdateCheck, type UpdateProgress } from "../../platform/updates";
import { PRODUCT_NAME } from "../../product";
import { Dialog } from "../Dialog";
import { saveOpenEditors } from "../editor/openEditor";
import { useLoad } from "../useLoad";
import { formatInstant } from "../format";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useCore } from "../../core/CoreProvider";
import type { NotePath, ParsedNote } from "../../core/types";
import { isWebAddress } from "../../platform/webAddress";
import { ReadOnlyEnvProvider, ReadOnlyNote, type ReadOnlyEnv } from "../print/ReadOnlyNote";

type Available = Extract<UpdateCheck, { kind: "available" }>;

/** What the last check came to. */
type Status = { readonly kind: "idle" } | { readonly kind: "checking" } | { readonly kind: "checked"; readonly result: UpdateCheck } | { readonly kind: "failed" };

interface Updates {
  readonly status: Status;
  /** Checks now, offering what it finds even if that version was skipped. */
  readonly checkNow: () => void;
  /** Shows the dialog for a version found already. */
  readonly show: (offer: Available) => void;
}

const UpdatesContext = createContext<Updates | null>(null);

/** Runs the automatic check and shows the offer; Settings → Updates reads it. */
export function UpdatesProvider({ children }: { readonly children: ReactNode }) {
  const updates = usePlatform().updates;
  const [auto] = autoCheck.use();
  const [status, setStatus] = useState<Status>({ kind: "idle" });
  const [offer, setOffer] = useState<Available | null>(null);
  const run = useCallback(
    (manual: boolean) => {
      if (updates === undefined) return;
      setStatus({ kind: "checking" });
      updates.check().then(
        (result) => {
          setStatus({ kind: "checked", result });
          // An answer from GitHub (a build that isn't installed asks nothing): said under "Check now".
          if (result.kind !== "notBundled") lastChecked.write(new Date().toISOString());
          // A skipped version is offered again only when asked for (R-3.6.168).
          if (result.kind === "available" && (manual || result.version !== skippedVersion.read())) setOffer(result);
        },
        () => {
          // Offline or GitHub unreachable: said in Settings, never an error (R-3.6.168).
          setStatus({ kind: "failed" });
        },
      );
    },
    [updates],
  );
  useEffect(() => {
    if (updates === undefined || !auto) return;
    const first = setTimeout(() => {
      run(false);
    }, FIRST_CHECK_MS);
    const every = setInterval(() => {
      run(false);
    }, CHECK_EVERY_MS);
    return () => {
      clearTimeout(first);
      clearInterval(every);
    };
  }, [updates, auto, run]);
  const value = useMemo<Updates>(
    () => ({
      status,
      checkNow: () => {
        run(true);
      },
      show: setOffer,
    }),
    [status, run],
  );
  return (
    <UpdatesContext.Provider value={value}>
      {children}
      {offer !== null && (
        <UpdateDialog
          offer={offer}
          onClose={() => {
            setOffer(null);
          }}
        />
      )}
    </UpdatesContext.Provider>
  );
}

/** Settings → Updates (R-3.6.168): the tick box, "Check now" and what the last check found. */
export function UpdateSetting() {
  const t = useT();
  const updates = useContext(UpdatesContext);
  const platform = usePlatform();
  const desktop = platform.updates !== undefined;
  // The version running (R-3.6.168): a release's is its tag without the "v". A build that isn't
  // the tagged release (a local or untagged build) says so, so it is never taken for the release
  // (assumed 2026-12-13, docs/assumptions/general.md#a6).
  const info = useLoad(() => platform.appInfo(), [platform]);
  const running = info.status === "ready" ? info.value : null;
  const [auto, setAuto] = autoCheck.use();
  const [last] = lastChecked.use();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const headingId = useId();
  const hintId = useId();
  // The web build has no updates of its own (R-3.6.168).
  if (updates === null || !desktop) return null;
  const { status } = updates;
  return (
    <section className="settings__section" aria-labelledby={headingId}>
      <h2 id={headingId}>{t("update.heading")}</h2>
      {running !== null && <p className="settings__version">{t(running.released ? "update.current" : "update.currentDevelopment", { version: running.appVersion })}</p>}
      <label className="field-check">
        <input
          type="checkbox"
          aria-describedby={hintId}
          checked={auto}
          onChange={(event) => {
            setAuto(event.target.checked);
          }}
        />
        <span>{t("update.auto")}</span>
      </label>
      <p id={hintId} className="detail__empty">
        {t("update.autoHint", { product: PRODUCT_NAME })}
      </p>
      <p className="settings__links">
        <button type="button" className="button" disabled={status.kind === "checking"} onClick={updates.checkNow}>
          {t("update.checkNow")}
        </button>
      </p>
      <p role="status">
        <StatusLine status={status} onShow={updates.show} />
      </p>
      {last !== null && <p className="detail__empty">{t("update.lastChecked", { when: formatInstant(intl, last, dateFormat) })}</p>}
    </section>
  );
}

function StatusLine({ status, onShow }: { readonly status: Status; readonly onShow: (offer: Available) => void }) {
  const t = useT();
  switch (status.kind) {
    case "idle":
      return null;
    case "checking":
      return <>{t("update.checking")}</>;
    case "failed":
      return <>{t("update.checkFailed")}</>;
    case "checked": {
      const { result } = status;
      switch (result.kind) {
        case "notBundled":
          return <>{t("update.notBundled", { product: PRODUCT_NAME })}</>;
        case "upToDate":
          return <>{t("update.upToDate", { product: PRODUCT_NAME, version: result.version })}</>;
        case "available":
          return (
            <>
              {t("update.availableStatus", { product: PRODUCT_NAME, version: result.version })}{" "}
              <button
                type="button"
                className="button"
                onClick={() => {
                  onShow(result);
                }}
              >
                {t("update.show")}
              </button>
            </>
          );
      }
    }
  }
}

/** Where the dialog is: asking, saving, downloading (with progress), installing, or stopped by `error`. */
type Phase =
  | { readonly kind: "ask" }
  | { readonly kind: "saving" }
  | { readonly kind: "downloading"; readonly progress: UpdateProgress | null }
  | { readonly kind: "installing" }
  | { readonly kind: "unsaved" }
  | { readonly kind: "failed"; readonly error: CoreError };

/** What stopped an update, said in the user's words (the shell's codes, update.rs). */
const FAILURES = {
  invalid: "update.failedSignature",
  io: "update.failedInstall",
  conflict: "update.failedAgain",
} as const;

/** The offer of a newer version (R-3.6.168). */
export function UpdateDialog({ offer, onClose }: { readonly offer: Available; readonly onClose: () => void }) {
  const t = useT();
  const intl = useIntl();
  const platform = usePlatform();
  const [, setSkipped] = skippedVersion.use();
  const [phase, setPhase] = useState<Phase>({ kind: "ask" });
  const titleId = useId();
  // From the first save on, nothing closes the dialog or starts the update again: closed during
  // the save, the update would still run after the user chose Later (R-3.6.168).
  const busy = phase.kind === "saving" || phase.kind === "downloading" || phase.kind === "installing";
  const running = useRef(false);
  const updates = platform.updates;

  const saveDownloadInstall = async (api: NonNullable<typeof updates>) => {
    setPhase({ kind: "saving" });
    // Nothing typed is lost (E13): every open editor is saved before the download and again
    // before the restart; a note that can't be saved stops the update, its editor saying why.
    if (!(await saveOpenEditors())) {
      setPhase({ kind: "unsaved" });
      return;
    }
    setPhase({ kind: "downloading", progress: null });
    try {
      await api.download(offer.version, (progress) => {
        setPhase({ kind: "downloading", progress });
      });
      if (!(await saveOpenEditors())) {
        setPhase({ kind: "unsaved" });
        return;
      }
      setPhase({ kind: "installing" });
      await api.install(offer.version);
    } catch (raw: unknown) {
      setPhase({ kind: "failed", error: toCoreError(raw) });
    }
  };

  const install = async () => {
    if (updates === undefined || running.current) return;
    running.current = true;
    try {
      await saveDownloadInstall(updates);
    } finally {
      running.current = false;
    }
  };

  const percent = (progress: UpdateProgress) =>
    progress.total === null || progress.total <= 0 ? null : intl.formatNumber(Math.min(progress.downloaded / progress.total, 1), { style: "percent" });

  return (
    // Shown until a choice is made (product owner, 2026-12-13: "It should show until accepted or
    // dismissed"): only its buttons close it, never Escape or a click beside it, which could
    // dismiss an offer that opened on its own while the user was working. For the same reason it
    // opens with focus on its title, which no key activates: on the first button ("Skip this
    // version", when there are no notes), a Space or Enter typed for the app would choose it.
    <Dialog labelledBy={titleId} className="update-dialog" initialFocus=".dialog__title">
      <h2 id={titleId} className="dialog__title" tabIndex={-1}>
        {t("update.title", { product: PRODUCT_NAME, version: offer.version })}
      </h2>
      <p>{t("update.current", { version: offer.current })}</p>
      {offer.notes !== null && offer.notes.trim() !== "" && <ReleaseNotes notes={offer.notes} version={offer.version} page={offer.page} />}
      <p className="settings__links">
        <a
          href={offer.page}
          onClick={(event) => {
            // Opened in the system's browser, never in the app's window (R-3.6.13).
            event.preventDefault();
            void platform.openWebLink(offer.page);
          }}
        >
          {t("update.releasePage")}
        </a>
      </p>
      {!offer.inPlace && <p>{t("update.packageHint", { product: PRODUCT_NAME })}</p>}
      <p role="status">
        {phase.kind === "downloading" && (phase.progress === null || percent(phase.progress) === null ? t("update.downloading") : t("update.downloadingPercent", { percent: percent(phase.progress) ?? "" }))}
        {phase.kind === "installing" && t("update.installing")}
        {phase.kind === "unsaved" && t("update.unsaved")}
        {phase.kind === "failed" && t(phase.error.code in FAILURES ? FAILURES[phase.error.code as keyof typeof FAILURES] : "update.failedDownload")}
      </p>
      <div className="dialog__actions">
        <button
          type="button"
          className="button"
          disabled={busy}
          onClick={() => {
            setSkipped(offer.version);
            onClose();
          }}
        >
          {t("update.skip")}
        </button>
        <button type="button" className="button" disabled={busy} onClick={onClose}>
          {t("update.later")}
        </button>
        {offer.inPlace ? (
          <button type="button" className="button button--primary" disabled={busy} onClick={() => void install()}>
            {t("update.install")}
          </button>
        ) : (
          <button
            type="button"
            className="button button--primary"
            onClick={() => {
              void platform.openWebLink(offer.page);
              onClose();
            }}
          >
            {t("update.openDownload")}
          </button>
        )}
      </div>
    </Dialog>
  );
}

/**
 * Where a release's notes link from: their file as tagged (`docs/release-notes/` at the tag, as
 * release.yml makes the release page's links), found from the release page
 * (`…/releases/tag/v0.1.4` → `…/blob/v0.1.4/docs/release-notes/`).
 */
export function notesBase(page: string): string {
  return `${page.replace("/releases/tag/", "/blob/")}/docs/release-notes/`;
}

/**
 * A link in the release notes as the web address it opens: relative ones from {@link notesBase};
 * `null` for anything that isn't a web address, which opens nothing.
 */
export function notesLink(target: string, page: string): string | null {
  try {
    const url = new URL(target, notesBase(page)).href;
    return isWebAddress(url) ? url : null;
  } catch {
    return null;
  }
}

/**
 * A release's notes as the app draws a note read-only (R-3.6.168; product owner, 2026-12-14),
 * from the core's parse (only vault-core reads markdown): headings, lists, bold, code and links,
 * which open in the system's browser; a paragraph's lines flow as one, as the notes are read. Until the parse is in, and if it fails, they show as
 * written, so they are never missing.
 */
function ReleaseNotes({ notes, version, page }: { readonly notes: string; readonly version: string; readonly page: string }) {
  const t = useT();
  const core = useCore();
  const platform = usePlatform();
  const path = `release-notes/${version}.md` as NotePath;
  const [parsed, setParsed] = useState<ParsedNote | null>(null);
  useEffect(() => {
    let alive = true;
    core.parseNote(path, notes).then(
      (next) => {
        if (alive) setParsed(next);
      },
      // Shown as written: the notes are there either way, and nothing is wrong in the app.
      () => undefined,
    );
    return () => {
      alive = false;
    };
  }, [core, path, notes]);
  const env = useMemo<ReadOnlyEnv>(() => {
    const open = (target: string) => {
      const url = notesLink(target, page);
      if (url !== null) void platform.openWebLink(url);
    };
    return {
      vault: null,
      print: false,
      revision: 0,
      onOpenPdf: (target) => {
        open(target);
      },
      openNote: (target) => {
        open(target);
      },
      openLink: (_from, link) => {
        open(link.target);
      },
    };
  }, [page, platform]);
  return (
    <div className={parsed === null ? "update-dialog__notes update-dialog__notes--text" : "update-dialog__notes"} tabIndex={0} aria-label={t("update.notes")}>
      {parsed === null ? (
        notes
      ) : (
        <ReadOnlyEnvProvider value={env}>
          <ReadOnlyNote path={path} text={notes} parsed={parsed} linkStates={new Map()} reflow />
        </ReadOnlyEnvProvider>
      )}
    </div>
  );
}
