// SPDX-License-Identifier: AGPL-3.0-or-later
// Today's note (R-3.6.103; docs/proposals/notes-round.md §3.2): the command, its shortcut and
// the row at the top of the Notes tab open the note for the device's today (R-3.6.32) in the
// vault new things go to. The core finds the note at the `daily_note` path, or makes it when it
// is missing (`open_daily_note`, R-3.3.98), so opening it twice, or on two devices, makes one.
import { useCallback } from "react";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useAppState, type AppState } from "../AppState";
import { ERROR_MESSAGES } from "../errors";
import { go } from "../go";
import { localDate } from "../tasks/dates";
import { useToast } from "../Toast";

/**
 * Opens today's note, made first when missing; a toast says why it can't be. Null without a vault.
 * The app's state is passed in: the shell holds it before it provides it.
 */
export function useOpenDailyNote({ target, vaults, bump }: Pick<AppState, "target" | "vaults" | "bump">): (() => void) | null {
  const t = useT();
  const core = useCore();
  const toast = useToast();
  // The chosen vault's daily note, else the first open vault's (R-3.6.149, assumed 2026-12-07).
  const id = target?.id;
  // The address names the vault only when several are open, as `useInVault` does.
  const several = (vaults?.length ?? 0) > 1;
  const open = useCallback(() => {
    if (id === undefined) return;
    core.applyOps(id, [{ kind: "open_daily_note", date: localDate(new Date()) }]).then(
      (result) => {
        if (result.changes.length > 0) bump();
        if (result.created !== null) go(formatHash({ section: "notes", path: result.created, ...(several ? { vault: id } : {}) }));
      },
      (raw: unknown) => {
        const error = toCoreError(raw);
        // A pattern that names no note is the vault's setting, not a failure (R-3.1.74).
        toast({
          text: error.code === "invalid" && error.field === "daily_note" ? t("daily.invalidPattern") : t("daily.failed", { reason: t(ERROR_MESSAGES[error.code]) }),
        });
      },
    );
  }, [core, id, several, bump, toast, t]);
  return id === undefined ? null : open;
}

/** The Notes tab's "Today's note" row, above Recent (R-3.6.103). */
export function DailyNoteRow({ onNavigate }: { readonly onNavigate: () => void }) {
  const t = useT();
  const open = useOpenDailyNote(useAppState());
  if (open === null) return null;
  return (
    <div className="sidebar__group sidebar__daily">
      <button
        type="button"
        className="nav__subitem sidebar__daily-button"
        onClick={() => {
          onNavigate();
          open();
        }}
      >
        <svg className="sidebar__daily-icon" viewBox="0 0 24 24" aria-hidden="true">
          <path d="M5 5h14a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1zM4 10h16M8 3v4M16 3v4" />
        </svg>
        {t("daily.title")}
      </button>
    </div>
  );
}
