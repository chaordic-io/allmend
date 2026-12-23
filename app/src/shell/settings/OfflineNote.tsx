// SPDX-License-Identifier: AGPL-3.0-or-later
import { useEffect, useState } from "react";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";

/**
 * On the web, where the browser doesn't keep the app's files for use offline (no service worker:
 * a server whose certificate it doesn't trust, plain `http://`, a browser without them), Settings
 * says so and what makes it work (R-3.12.16; docs/proposals/app-sync.md §3.11). Nothing otherwise.
 */
export function OfflineNote() {
  const t = useT();
  const offlineUse = usePlatform().offlineUse;
  const [unavailable, setUnavailable] = useState(false);
  useEffect(() => {
    if (offlineUse === undefined) return;
    let live = true;
    void offlineUse().then((use) => {
      if (live) setUnavailable(use === "unavailable");
    });
    return () => {
      live = false;
    };
  }, [offlineUse]);
  if (!unavailable) return null;
  return <p className="field-hint">{t("settings.offlineUnavailable")}</p>;
}
