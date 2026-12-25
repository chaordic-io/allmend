// SPDX-License-Identifier: AGPL-3.0-or-later
// One vault's sync in detail (app-sync §3.4, R-3.6.9): its state in words, what to do when it is
// signed out, has lost access or failed, when it last reached the server, and the files the last
// round left out with the CLI's advice. The sidebar's popover and Settings → Vaults show it.
import { useIntl } from "react-intl";
import type { SyncStatus } from "../core/types";
import { useDateFormat } from "../i18n/I18nProvider";
import type { MessageKey } from "../i18n/messages";
import { useT } from "../i18n/useT";
import { formatInstant, GLYPHS } from "./format";
import { syncClass, syncLabelKey } from "./syncStates";

/** What the user can do about a state, or why it is so; null when it needs no words. */
function helpKey(status: SyncStatus): MessageKey | null {
  if (status.state === "offline") return status.reason === "signedOut" ? "sync.signedOutHelp" : status.reason === "accessLost" ? "sync.accessLostHelp" : null;
  if (status.state !== "error") return null;
  // The shell's message is English for its log; the UI words the error by its code (R-3.6.10).
  if (status.code === "certificate") return "sync.errorCertificate";
  if (status.code === "remote") return "sync.errorRemote";
  if (status.code === "agentSignIn") return "sync.errorAgentSignIn";
  // A round past the vault owner's storage quota is said as that limit, not retried later (R-3.6.169, R-3.8.21).
  if (status.code === "quota") return "sync.errorQuota";
  return "sync.errorOther";
}

/** The state's words, with its dot: one line. */
export function SyncStateLine({ status }: { readonly status: SyncStatus }) {
  const t = useT();
  return (
    <span className={`sync ${syncClass(status)}`}>
      <span className="sync__dot" aria-hidden="true" />
      {t(syncLabelKey(status), status.state === "offline" ? { pending: status.pending } : undefined)}
    </span>
  );
}

/** One vault's sync beyond its state line: help, the server, the last sync, the skipped files. */
export function SyncDetails({ status }: { readonly status: SyncStatus }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const help = helpKey(status);
  const tooLarge = new Set(status.tooLarge ?? []);
  const skipped = status.skipped ?? [];
  return (
    <div className="sync-details">
      {help !== null && <p className={status.state === "error" ? "sync-details__help sync-details__help--error" : "sync-details__help"}>{t(help)}</p>}
      {status.server !== undefined && <p className="sync-details__line">{t("sync.server", { server: status.server })}</p>}
      {status.state !== "local" && (
        <p className="sync-details__line">
          {status.lastSync === undefined ? t("sync.neverSynced") : t("sync.lastSync", { time: formatInstant(intl, new Date(status.lastSync).toISOString(), dateFormat) })}
        </p>
      )}
      {skipped.length > 0 && (
        <>
          <p className="sync-details__line">{t("sync.skipped", { count: skipped.length })}</p>
          <ul className="sync-details__skipped">
            {skipped.map((path) => (
              <li key={path}>
                <code>{path}</code>
                {GLYPHS.separator}
                {t(tooLarge.has(path) ? "sync.tooLarge" : "sync.badName")}
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
