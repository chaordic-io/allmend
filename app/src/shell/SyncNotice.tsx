// SPDX-License-Identifier: AGPL-3.0-or-later
// The sync-tool notice (R-3.6.141): when a vault opens (or another becomes the current one) and
// the core has something new to tell this device (R-3.3.118: a sync tool it was not told about;
// R-3.3.116: another computer's per-computer state in `.allmend/local`; R-3.6.153: git already
// tracking that folder), it names the tool, what Allmend did and the fix for that tool, with a
// link to the help page (R-3.6.144). Dismissed per device by the core
// (`.allmend/local/sync-notice.json`). No fix is ever run for the person but Dropbox's, at their word.
import { useState } from "react";
import { useCore } from "../core/CoreProvider";
import type { SyncNotice as Notice, VaultSummary } from "../core/types";
import { useList, useT } from "../i18n/useT";
import { SYNC_HELP_URL } from "../product";
import { useReportError } from "./CoreErrorMessage";
import { useOpenWebLink } from "./openLink";
import { SYNC_TOOL_NAMES } from "./syncTools";
import { useLoad } from "./useLoad";
import { Copyable } from "./views/ConnectDialog";

/** Dropbox's step: done by this open, offered for an existing folder (asked first), or nothing. */
function DropboxStep({ notice, onExcluded }: { readonly notice: Notice; readonly onExcluded: () => void }) {
  const t = useT();
  const core = useCore();
  const report = useReportError();
  const [asking, setAsking] = useState(false);
  if (!notice.tools.includes("dropbox")) return null;
  if (notice.dropbox_excluded_now) return <p>{t("syncNotice.dropboxDone")}</p>;
  if (notice.dropbox_excluded) return <p>{t("syncNotice.dropboxExcluded")}</p>;
  // An existing `.allmend/local` is never excluded by itself: Dropbox then removes it from its
  // server and the other computers (R-3.3.118; spike §3, §5), so the person is told first.
  return (
    <div className="sync-notice__step">
      <p>{t("syncNotice.dropboxAsk")}</p>
      {asking ? (
        <div role="group" aria-label={t("syncNotice.dropboxButton")}>
          <p className="sync-notice__warning">{t("syncNotice.dropboxConfirm")}</p>
          <div className="dialog__actions">
            <button
              type="button"
              className="button"
              onClick={() => {
                setAsking(false);
              }}
            >
              {t("syncNotice.cancel")}
            </button>
            <button
              type="button"
              className="button button--primary"
              onClick={() => {
                core.excludeFromDropbox(notice.vault).then(onExcluded, (raw: unknown) => {
                  setAsking(false);
                  report(raw);
                });
              }}
            >
              {t("syncNotice.dropboxConfirmButton")}
            </button>
          </div>
        </div>
      ) : (
        <button
          type="button"
          className="button"
          onClick={() => {
            setAsking(true);
          }}
        >
          {t("syncNotice.dropboxButton")}
        </button>
      )}
    </div>
  );
}

/** The notice for one vault's notice. */
export function SyncNoticeCard({ notice, vaultName, onDismiss, onExcluded }: { readonly notice: Notice; readonly vaultName: string; readonly onDismiss: () => void; readonly onExcluded: () => void }) {
  const t = useT();
  const list = useList();
  const openWebLink = useOpenWebLink();
  // The verb agrees with how many tools the list names, where the language's does (`count`).
  const names = (tools: Notice["tools"]) => list(tools.map((tool) => SYNC_TOOL_NAMES[tool]));
  // git is named only when it tracks `.allmend/local` (R-3.6.153): its `.gitignore` covers the rest.
  const titled: Notice["tools"] = notice.git_untrack === null ? notice.tools : ["git", ...notice.tools];
  return (
    <section className="sync-notice" aria-label={t("syncNotice.label", { vault: vaultName })}>
      <h2 className="sync-notice__title">{titled.length > 0 ? t("syncNotice.title", { vault: vaultName, tools: names(titled), count: titled.length }) : t("syncNotice.titleOther", { vault: vaultName })}</h2>
      {notice.foreign !== null && <p>{t("syncNotice.foreign")}</p>}
      {notice.git_untrack !== null && (
        <div className="sync-notice__step">
          <p>{t("syncNotice.gitTracked")}</p>
          <Copyable label={t("syncNotice.gitCommandLabel")} text={notice.git_untrack} />
        </div>
      )}
      <DropboxStep notice={notice} onExcluded={onExcluded} />
      {notice.stignore_line !== null && (
        <div className="sync-notice__step">
          <p>{t("syncNotice.syncthing")}</p>
          <Copyable label={t("syncNotice.stignoreLabel")} text={notice.stignore_line} />
        </div>
      )}
      {/* §Q1 (a): these tools are supported, the help recommends Syncthing or git (product owner 2026-12-03). */}
      {notice.cannot_exclude.length > 0 && <p>{t("syncNotice.cannotExclude", { tools: names(notice.cannot_exclude), count: notice.cannot_exclude.length })}</p>}
      <div className="dialog__actions">
        <a
          className="sync-notice__help"
          href={SYNC_HELP_URL}
          onClick={(event) => {
            // Opened in the system's browser, never in the app's window (R-3.6.13).
            event.preventDefault();
            openWebLink(SYNC_HELP_URL);
          }}
        >
          {t("syncNotice.help")}
        </a>
        <button type="button" className="button button--primary" onClick={onDismiss}>
          {t("syncNotice.dismiss")}
        </button>
      </div>
    </section>
  );
}

/** A vault's notice, if the core has one for this device (R-3.6.141). */
export function SyncNotice({ vault: summary }: { readonly vault: VaultSummary }) {
  const vault = summary.id;
  const core = useCore();
  const report = useReportError();
  // Asked again after an exclusion, so the notice says what is now so.
  const [asked, setAsked] = useState(0);
  const [dismissed, setDismissed] = useState(false);
  const notice = useLoad(() => core.syncNotice(vault), [core, vault, asked]);
  if (notice.status !== "ready" || notice.value === null || dismissed) return null;
  return (
    <SyncNoticeCard
      notice={notice.value}
      vaultName={summary.name}
      onExcluded={() => {
        setAsked((n) => n + 1);
      }}
      onDismiss={() => {
        setDismissed(true);
        core.dismissSyncNotice(vault).catch(report);
      }}
    />
  );
}
