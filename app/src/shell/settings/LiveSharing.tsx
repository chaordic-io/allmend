// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId } from "react";
import { sharePresence } from "../../core/live";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";

/**
 * Settings → Accounts on the web served by a sync server (R-3.6.178; docs/proposals/app-sync.md
 * §Q15 (a)): whether the vaults' members see which note this device has open. Off, nobody does, and
 * this device never edits live with others; its edits still sync and merge. Kept per device.
 */
export function LiveSharing() {
  const t = useT();
  const hintId = useId();
  const [on, setOn] = sharePresence.use();
  if (usePlatform().live === undefined) return null;
  return (
    <>
      <label className="field-check">
        <input
          type="checkbox"
          aria-describedby={hintId}
          checked={on}
          onChange={(event) => {
            setOn(event.target.checked);
          }}
        />
        <span>{t("live.share")}</span>
      </label>
      <p id={hintId} className="detail__empty">
        {t("live.shareHint")}
      </p>
    </>
  );
}
