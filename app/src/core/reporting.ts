// SPDX-License-Identifier: AGPL-3.0-or-later
// Internal errors (bugs) are reported, not only shown (R-3.6.35, E9): every CoreApi call that
// rejects with `internal` is passed to the platform's report, then rejects as before. Expected
// codes (notFound, conflict, invalid, io, unavailable) are never reported.
import type { CoreApi } from "./api";
import { toCoreError, type CoreError } from "./errors";

export type ErrorReport = (error: CoreError, operation: string) => void;

/** Reports `raw` when it is an internal error; reporting never throws. */
export function reportIfInternal(report: ErrorReport, raw: unknown, operation: string): void {
  const error = toCoreError(raw);
  if (error.code !== "internal") return;
  try {
    report(error, operation);
  } catch {
    // A broken report must not hide the error it reports.
  }
}

/** `core` with every internal rejection reported. */
export function withErrorReports(core: CoreApi, report: ErrorReport): CoreApi {
  const wrapped = { ...core };
  const methods = core as unknown as Record<string, (...args: unknown[]) => Promise<unknown>>;
  for (const name of Object.keys(core) as (keyof CoreApi)[]) {
    if (name === "subscribe") continue;
    (wrapped as Record<string, unknown>)[name] = async (...args: unknown[]) => {
      try {
        return await methods[name]?.(...args);
      } catch (raw: unknown) {
        reportIfInternal(report, raw, name);
        throw raw;
      }
    };
  }
  return wrapped;
}
