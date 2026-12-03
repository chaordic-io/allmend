// SPDX-License-Identifier: AGPL-3.0-or-later
// "Undo all from <actor> since <time>" (R-3.6.114; docs/proposals/version-history.md step 4,
// §Q-a 4 (a)): a dry run first says how many changes and files it covers and which can't be
// undone; Confirm undoes what is clean, newest first, and reports the rest; "Undo" then takes
// the whole bulk undo back with its own changes. The core decides everything (R-3.10.42).
import { useEffect, useId, useRef, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type {
  Actor,
  BulkUndo,
  SkippedChange,
  SkipReason,
  VaultId,
} from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { useAppState, useInVault } from "../AppState";
import { isNotePath } from "../attachments/files";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { Dialog } from "../Dialog";
import { saveOpenEditor } from "../editor/openEditor";
import { formatInstant } from "../format";
import { formatHash } from "../../routing/routes";
import { useLoad } from "../useLoad";
import { opText } from "./describe";

const REASONS: Readonly<Record<SkipReason, MessageKey>> = {
  moved_on: "changes.bulk.reason.movedOn",
  already_undone: "changes.bulk.reason.alreadyUndone",
  unavailable: "changes.bulk.reason.unavailable",
  failed: "changes.bulk.reason.failed",
};

/** `at` as a `datetime-local` value in the device's zone, to the minute (rounded down, so the change at `at` is covered). */
export function localMinute(at: string): string {
  const d = new Date(at);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${String(d.getFullYear()).padStart(4, "0")}-${two(d.getMonth() + 1)}-${two(d.getDate())}T${two(d.getHours())}:${two(d.getMinutes())}`;
}

/** A `datetime-local` value as an RFC 3339 instant, or null when it is no time. */
function instantOf(local: string): string | null {
  const d = new Date(local);
  return local === "" || Number.isNaN(d.getTime()) ? null : d.toISOString();
}

/** The files a set of changes touched, per vault. */
function fileCount(reports: readonly BulkUndo[]): number {
  return new Set(
    reports.flatMap((r) =>
      r.undone.flatMap((u) =>
        [u.path, ...(u.from === null ? [] : [u.from])].map(
          (p) => `${r.vault}:${p}`,
        ),
      ),
    ),
  ).size;
}

/** The changes left as they are, each with its file (a note opens) and why. */
function Skipped({
  reports,
  labelledBy,
  onOpen,
}: {
  readonly reports: readonly BulkUndo[];
  readonly labelledBy: string;
  readonly onOpen: () => void;
}) {
  const t = useT();
  const inVault = useInVault();
  const items: (SkippedChange & { readonly vault: VaultId })[] =
    reports.flatMap((r) => r.skipped.map((s) => ({ ...s, vault: r.vault })));
  if (items.length === 0) return null;
  return (
    <ul className="bulk-undo__skipped" aria-labelledby={labelledBy}>
      {items.map((s) => (
        <li key={`${s.vault}:${s.change}`}>
          {isNotePath(s.path) && s.op !== "delete" ? (
            <a
              href={formatHash({
                section: "notes",
                path: s.path,
                ...inVault(s.vault),
              })}
              onClick={onOpen}
            >
              {opText(t, s.op, s.path)}
            </a>
          ) : (
            <span>{opText(t, s.op, s.path)}</span>
          )}
          <span className="bulk-undo__reason">{t(REASONS[s.reason])}</span>
        </li>
      ))}
    </ul>
  );
}

/**
 * Saves the text typed in any open editor of a file `reports` undo (or put back) first, so the
 * write works on what the person sees and the editor never writes it back over it (E13); throws
 * what failed to save.
 */
async function saveEditors(reports: readonly BulkUndo[]): Promise<void> {
  for (const r of reports)
    for (const u of r.undone)
      for (const path of [u.path, ...(u.from === null ? [] : [u.from])]) {
        const unsaved = await saveOpenEditor(r.vault, path);
        if (unsaved !== null) throw unsaved;
      }
}

/**
 * Where the dialog is. "done" may carry what an "Undo" already put back in some vaults while
 * it failed in others: those others stay "done", so their "Undo" can be pressed again.
 */
type Phase =
  | { readonly kind: "preview" }
  | {
      readonly kind: "done";
      readonly reports: readonly BulkUndo[];
      readonly reverted: readonly BulkUndo[];
    }
  | { readonly kind: "reverted"; readonly reports: readonly BulkUndo[] };

/** Per vault's report, what its write gave back, and the reports whose write failed with the first failure, if any. */
function settle<T>(
  reports: readonly BulkUndo[],
  results: readonly (PromiseSettledResult<T> | null)[],
): {
  readonly ok: T[];
  readonly failed: BulkUndo[];
  readonly failure: { readonly reason: unknown } | null;
} {
  const first = results.find((r) => r?.status === "rejected");
  return {
    ok: results.flatMap((r) => (r?.status === "fulfilled" ? [r.value] : [])),
    failed: reports.filter((_, i) => results[i]?.status === "rejected"),
    failure: first?.status === "rejected" ? { reason: first.reason } : null,
  };
}

/** Each write's settled result, or null where `write` had nothing to do. */
function settleEach(
  reports: readonly BulkUndo[],
  write: (r: BulkUndo) => Promise<BulkUndo> | null,
): Promise<(PromiseSettledResult<BulkUndo> | null)[]> {
  return Promise.all(
    reports.map((r) => {
      const pending = write(r);
      return pending === null
        ? Promise.resolve(null)
        : pending.then(
            (value): PromiseSettledResult<BulkUndo> => ({
              status: "fulfilled",
              value,
            }),
            (reason: unknown): PromiseSettledResult<BulkUndo> => ({
              status: "rejected",
              reason,
            }),
          );
    }),
  );
}

/**
 * The bulk undo of `actor`'s changes in `vaults` since a time (prefilled with `since`, changeable
 * to the minute): the dry run, Confirm, the summary with its "Undo", and what couldn't be done.
 * `who` names the actor as the feed shows it (an agent by its display name, R-3.6.83).
 */
export function BulkUndoDialog({
  actor,
  who,
  vaults,
  since: initial,
  onClose,
}: {
  readonly actor: Actor;
  readonly who: string;
  readonly vaults: readonly VaultId[];
  readonly since: string;
  readonly onClose: () => void;
}) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const fail = useReportError();
  const { bump } = useAppState();
  const { preference } = useDateFormat();
  const titleId = useId();
  const sinceId = useId();
  const skippedId = useId();
  const notRevertedId = useId();
  const [local, setLocal] = useState(() => localMinute(initial));
  const [phase, setPhase] = useState<Phase>({ kind: "preview" });
  const [busy, setBusy] = useState(false);
  const since = instantOf(local);
  const result = useRef<HTMLParagraphElement>(null);
  // The result takes focus once when it appears, so a screen reader reads it and Tab goes on to
  // its actions; a later re-render (a background write) leaves focus where it is.
  useEffect(() => {
    if (phase.kind !== "preview") result.current?.focus();
  }, [phase.kind]);
  // The dry run (R-3.10.42): what Confirm would do now, per vault, with the time it was run for.
  const loaded = useLoad(
    async () => ({
      since,
      reports:
        since === null
          ? []
          : await Promise.all(
              vaults.map((v) => core.undoSince(v, { since, actor }, true)),
            ),
    }),
    [core, since, actor, vaults.join("\n")],
  );
  // A dry run for another time than the one shown is still being replaced: it is never shown as
  // the answer, nor confirmed (R-3.6.114: Confirm undoes what the dry run showed).
  const preview:
    | typeof loaded
    | { readonly status: "ready"; readonly value: readonly BulkUndo[] } =
    loaded.status !== "ready"
      ? loaded
      : loaded.value.since === since
        ? { status: "ready", value: loaded.value.reports }
        : { status: "loading" };
  const undoable =
    preview.status === "ready"
      ? preview.value.reduce((n, r) => n + r.undone.length, 0)
      : 0;
  const skipped = (reports: readonly BulkUndo[]) =>
    reports.reduce((n, r) => n + r.skipped.length, 0);

  /**
   * Saves the editors, then runs `write` in each vault. The vaults whose write succeeded go on
   * to `kind` (so their "Undo" stays offered) even when another vault's failed, which is
   * reported; a vault whose "Undo" failed stays "done", so it can be pressed again. The feed
   * reloads after any write.
   */
  const writeEach = async (
    reports: readonly BulkUndo[],
    kind: "done" | "reverted",
    write: (r: BulkUndo) => Promise<BulkUndo> | null,
  ) => {
    setBusy(true);
    try {
      await saveEditors(reports);
    } catch (raw) {
      fail(raw);
      setBusy(false);
      return;
    }
    const { ok, failed, failure } = settle(
      reports,
      await settleEach(reports, write),
    );
    bump();
    if (kind === "reverted" && failed.length > 0)
      setPhase({ kind: "done", reports: failed, reverted: ok });
    else if (kind === "done" && ok.length > 0)
      setPhase({ kind, reports: ok, reverted: [] });
    else if (kind === "reverted" && ok.length > 0)
      setPhase({ kind, reports: ok });
    if (failure !== null) fail(failure.reason);
    setBusy(false);
  };

  // Each vault's dry run said since and up to when: Confirm undoes what it showed, nothing more.
  const run = (dry: {
    readonly since: string;
    readonly reports: readonly BulkUndo[];
  }) =>
    writeEach(dry.reports, "done", (r) =>
      core.undoSince(
        r.vault,
        { since: dry.since, until: r.until, actor },
        false,
      ),
    );

  const revert = (reports: readonly BulkUndo[]) =>
    writeEach(reports, "reverted", (r) => {
      const ids = r.undone.flatMap((u) => (u.undo === null ? [] : [u.undo]));
      return ids.length === 0 ? null : core.undoChanges(r.vault, ids, false);
    });

  const time = since === null ? local : formatInstant(intl, since, preference);
  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="dialog--wide">
      <h2 id={titleId} className="dialog__title">
        {t("changes.bulk.title", { actor: who })}
      </h2>
      {phase.kind === "preview" && (
        <>
          <label className="field" htmlFor={sinceId}>
            <span className="field__label">{t("changes.bulk.since")}</span>
            <input
              id={sinceId}
              type="datetime-local"
              value={local}
              onChange={(event) => {
                setLocal(event.target.value);
              }}
            />
          </label>
          <div role="status" className="bulk-undo__preview">
            {since === null && <p>{t("changes.bulk.pickTime")}</p>}
            {since !== null && preview.status === "loading" && (
              <p className="section__status">{t("changes.bulk.checking")}</p>
            )}
            {preview.status === "error" && (
              <CoreErrorMessage error={preview.error} />
            )}
            {since !== null && preview.status === "ready" && (
              <>
                <p>
                  {undoable === 0
                    ? t("changes.bulk.nothing", { time })
                    : t("changes.bulk.willUndo", {
                        count: undoable,
                        files: fileCount(preview.value),
                        time,
                      })}
                </p>
                {skipped(preview.value) > 0 && (
                  <p id={skippedId}>
                    {t("changes.bulk.cantUndo", {
                      count: skipped(preview.value),
                    })}
                  </p>
                )}
              </>
            )}
          </div>
          {preview.status === "ready" && (
            <Skipped
              reports={preview.value}
              labelledBy={skippedId}
              onOpen={onClose}
            />
          )}
          <p className="detail__empty">{t("changes.bulk.body")}</p>
          <div className="dialog__actions">
            <button type="button" className="button" onClick={onClose}>
              {t("capture.cancel")}
            </button>
            <button
              type="button"
              className="button button--primary"
              disabled={busy || preview.status !== "ready" || undoable === 0}
              onClick={() => {
                if (
                  preview.status === "ready" &&
                  loaded.status === "ready" &&
                  loaded.value.since !== null
                )
                  void run({
                    since: loaded.value.since,
                    reports: preview.value,
                  });
              }}
            >
              {t("changes.bulk.confirm", { count: undoable })}
            </button>
          </div>
        </>
      )}
      {phase.kind !== "preview" && (
        <>
          <div role="status" className="bulk-undo__result">
            {phase.kind === "done" && phase.reverted.length > 0 && (
              <>
                <p>
                  {t("changes.bulk.reverted", {
                    count: phase.reverted.reduce(
                      (n, r) => n + r.undone.length,
                      0,
                    ),
                  })}
                </p>
                {skipped(phase.reverted) > 0 && (
                  <p id={notRevertedId}>
                    {t("changes.bulk.notReverted", {
                      count: skipped(phase.reverted),
                    })}
                  </p>
                )}
              </>
            )}
            <p tabIndex={-1} ref={result}>
              {phase.kind === "done"
                ? t("changes.bulk.done", {
                    count: phase.reports.reduce(
                      (n, r) => n + r.undone.length,
                      0,
                    ),
                  })
                : t("changes.bulk.reverted", {
                    count: phase.reports.reduce(
                      (n, r) => n + r.undone.length,
                      0,
                    ),
                  })}
            </p>
            {skipped(phase.reports) > 0 && (
              <p id={skippedId}>
                {t(
                  phase.kind === "done"
                    ? "changes.bulk.notUndone"
                    : "changes.bulk.notReverted",
                  { count: skipped(phase.reports) },
                )}
              </p>
            )}
          </div>
          {phase.kind === "done" && (
            <Skipped
              reports={phase.reverted}
              labelledBy={notRevertedId}
              onOpen={onClose}
            />
          )}
          <Skipped
            reports={phase.reports}
            labelledBy={skippedId}
            onOpen={onClose}
          />
          <div className="dialog__actions">
            {phase.kind === "done" &&
              phase.reports.some((r) => r.undone.length > 0) && (
                <button
                  type="button"
                  className="button"
                  disabled={busy}
                  onClick={() => void revert(phase.reports)}
                >
                  {t("changes.bulk.revert")}
                </button>
              )}
            <button
              type="button"
              className="button button--primary"
              onClick={onClose}
            >
              {t("history.closeVersion")}
            </button>
          </div>
        </>
      )}
    </Dialog>
  );
}
