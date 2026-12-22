// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId, useRef, useState } from "react";
import type { VaultId } from "../core/types";
import { useT } from "../i18n/useT";
import { formatHash } from "../routing/routes";
import { SyncDetails, SyncStateLine } from "./SyncDetails";
import { shownStatus, stateOf, syncClass, syncLabelKey, useSyncStates } from "./syncStates";
import { usePressOutside } from "./usePressOutside";

/** An open vault the popover lists, by its id and name. */
export interface NamedVault {
  readonly id: VaultId;
  readonly name: string;
}

/**
 * 06-ux "Sync status": on this device, synced, syncing, offline (n changes waiting), signed out,
 * access lost or error. Offline, signed out and access lost are normal states, styled like the
 * others; only error stands out (R-3.6.9). With several vaults on servers, the most urgent state
 * across them (R-3.4.35): one vault's event updates only that vault's state, and a vault that is
 * closed no longer counts. A click opens a popover with each open vault's state, last sync and
 * skipped files (app-sync §3.4), when the vaults are known (`vaults`, the open vaults; null
 * while they load).
 */
export function SyncStatusIndicator({ vaults = null, onNavigate }: { readonly vaults?: readonly NamedVault[] | null; readonly onNavigate?: () => void }) {
  const t = useT();
  const known = useSyncStates(vaults?.map((v) => v.id) ?? null);
  const [shownPopover, setShownPopover] = useState(false);
  const popoverId = useId();
  const stateId = useId();
  const button = useRef<HTMLButtonElement>(null);
  const popover = useRef<HTMLDivElement>(null);
  usePressOutside(shownPopover, [button, popover], () => {
    setShownPopover(false);
  });
  if (known === null) return null;
  const status = shownStatus(known);
  const label = t(syncLabelKey(status), status.state === "offline" ? { pending: status.pending } : undefined);
  const indicator = (
    <span className={`sync ${syncClass(status)}`} role="status" aria-label={t("sync.label")}>
      <span className="sync__dot" aria-hidden="true" />
      <span id={stateId}>{label}</span>
    </span>
  );
  // The button stays while the vaults are known, so the live region is never replaced as states change.
  if (vaults === null || vaults.length === 0) return <p className="sync-indicator">{indicator}</p>;
  return (
    <div
      className="sync-indicator"
      onKeyDown={(event) => {
        // Escape on the button or in the popover closes it, and the focus goes back to the button.
        if (event.key === "Escape" && shownPopover) {
          event.stopPropagation();
          setShownPopover(false);
          button.current?.focus();
        }
      }}
    >
      <button
        ref={button}
        type="button"
        className="sync-indicator__button"
        aria-label={t("sync.details")}
        // The state inside a button is not read with it: a screen reader focusing the button
        // hears the state as its description, not only "Sync details".
        aria-describedby={stateId}
        aria-expanded={shownPopover}
        aria-controls={shownPopover ? popoverId : undefined}
        onClick={() => {
          setShownPopover((now) => !now);
        }}
      >
        {indicator}
      </button>
      {shownPopover && (
        <div
          ref={popover}
          id={popoverId}
          className="sync-popover"
          role="dialog"
          aria-label={t("sync.details")}
        >
          {vaults.map((vault) => {
            const own = stateOf(known, vault.id);
            return (
              <section key={vault.id} className="sync-popover__vault" aria-label={vault.name}>
                <h3 className="sync-popover__name">{vault.name}</h3>
                {/* A vault the shell's summary hasn't listed yet: no state rather than a guessed one. */}
                {own !== null && <SyncStateLine status={own} />}
                {own !== null && <SyncDetails status={own} />}
              </section>
            );
          })}
          <a
            className="sync-popover__settings"
            href={formatHash({ section: "settings" })}
            onClick={() => {
              setShownPopover(false);
              onNavigate?.();
            }}
          >
            {t("sync.settings")}
          </a>
        </div>
      )}
    </div>
  );
}
