// SPDX-License-Identifier: AGPL-3.0-or-later
// The web app's own updates (R-3.12.17; docs/proposals/web-app-updates.md): the bar at the bottom
// of the window once a new version is ready, and Settings → Updates with the version and "Check
// for a new version". Web only: without `platform.webUpdates` (the desktop, whose updater is
// ./Updates.tsx, and a development server) nothing here shows or runs.
import { useCallback, useId, useState, useSyncExternalStore } from "react";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";
import { PRODUCT_NAME } from "../../product";
import type { WebCheck, WebUpdatesApi, WebUpdateStatus } from "../../pwa/webUpdates";
import { useLoad } from "../useLoad";
import "./webUpdates.css";

const noUpdates = () => () => undefined;
const noStatus = (): WebUpdateStatus => "none";

/** Where the page is with a new version, kept current; "none" without web updates. */
function useWebUpdateStatus(updates: WebUpdatesApi | undefined): WebUpdateStatus {
  const subscribe = useCallback((listener: () => void) => (updates === undefined ? noUpdates() : updates.onStatus(listener)), [updates]);
  const snapshot = useCallback(() => (updates === undefined ? noStatus() : updates.status()), [updates]);
  return useSyncExternalStore(subscribe, snapshot);
}

/** Restart, busy while the app restarts. */
function RestartButton({ updates, status }: { readonly updates: WebUpdatesApi; readonly status: WebUpdateStatus }) {
  const t = useT();
  const restarting = status === "restarting";
  return (
    <button type="button" className="button button--primary" disabled={restarting} aria-busy={restarting} onClick={() => void updates.restart()}>
      {t(restarting ? "webUpdate.restarting" : "webUpdate.restart")}
    </button>
  );
}

/**
 * The bar once a new version is ready (R-3.12.17): no close button, and nothing (Escape included)
 * closes it; it stays until the user restarts, or says that a note held the restart back. The
 * region is there from the start, so a screen reader hears the bar as it appears.
 */
export function WebUpdateBar() {
  const t = useT();
  const updates = usePlatform().webUpdates;
  const status = useWebUpdateStatus(updates);
  if (updates === undefined) return null;
  return (
    <div role="status" aria-label={t("webUpdate.barLabel")} className="web-update-region">
      {status !== "none" && (
        <div className="web-update-bar">
          <span className="web-update-bar__text">{t(status === "unsaved" ? "webUpdate.unsaved" : "webUpdate.ready", { product: PRODUCT_NAME })}</span>
          <RestartButton updates={updates} status={status} />
        </div>
      )}
    </div>
  );
}

/** What the last "Check for a new version" came to. */
type Checked = { readonly kind: "idle" } | { readonly kind: "checking" } | { readonly kind: "done"; readonly result: WebCheck };

/** Settings → Updates in the web app (R-3.12.17): the version and build, and "Check for a new version". */
export function WebUpdateSetting() {
  const updates = usePlatform().webUpdates;
  if (updates === undefined) return null;
  return <WebUpdateSection updates={updates} />;
}

function WebUpdateSection({ updates }: { readonly updates: WebUpdatesApi }) {
  const t = useT();
  const headingId = useId();
  const running = useLoad(() => updates.running(), [updates]);
  const status = useWebUpdateStatus(updates);
  const [checked, setChecked] = useState<Checked>({ kind: "idle" });
  const build = running.status === "ready" ? (running.value?.build ?? null) : null;
  // Where no worker is registered there is nothing to check (R-3.12.16 says why the app won't open offline).
  const registered = running.status === "ready" && running.value !== null;
  const check = () => {
    setChecked({ kind: "checking" });
    updates.check().then(
      (result) => {
        setChecked({ kind: "done", result });
      },
      () => {
        setChecked({ kind: "done", result: "failed" });
      },
    );
  };
  return (
    <section className="settings__section" aria-labelledby={headingId}>
      <h2 id={headingId}>{t("update.heading")}</h2>
      <p className="settings__version">{build === null ? t("webUpdate.versionOnly", { version: updates.appVersion }) : t("webUpdate.version", { version: updates.appVersion, build })}</p>
      {registered && (
        <p className="settings__links">
          <button type="button" className="button" disabled={checked.kind === "checking"} onClick={check}>
            {t("webUpdate.check")}
          </button>
        </p>
      )}
      <p role="status">
        {checked.kind === "checking" && t("webUpdate.checking")}
        {checked.kind === "done" && checked.result === "latest" && t("webUpdate.latest", { product: PRODUCT_NAME })}
        {checked.kind === "done" && checked.result === "failed" && t("webUpdate.failed")}
        {checked.kind === "done" && checked.result === "ready" && (
          <>
            {t(status === "unsaved" ? "webUpdate.unsaved" : "webUpdate.ready", { product: PRODUCT_NAME })} <RestartButton updates={updates} status={status} />
          </>
        )}
      </p>
    </section>
  );
}
