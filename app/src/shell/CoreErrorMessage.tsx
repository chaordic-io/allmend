// SPDX-License-Identifier: AGPL-3.0-or-later
// How a core error is told to the user: in words from the catalogue (errors.ts), as an alert in
// place or as a toast. One place to change how errors are worded or announced.
import { useCallback } from "react";
import { CoreError, toCoreError, type CoreErrorCode } from "../core/errors";
import { useList, useT } from "../i18n/useT";
import { errorReason } from "./errors";
import { useToast } from "./Toast";

/**
 * A core error in words, as an alert where it happened: worded as a toast words it (errorReason),
 * so a refusal (a read-only file, R-3.6.76; a record of connections that can't be changed,
 * R-3.6.77; …) is named rather than told to try again.
 */
export function CoreErrorMessage({ error }: { readonly error: CoreError | CoreErrorCode }) {
  const t = useT();
  const list = useList();
  return (
    <p className="section__status section__status--error" role="alert">
      {errorReason(t, list, typeof error === "string" ? new CoreError(error) : error)}
    </p>
  );
}

/** Reports a failed action's error (anything thrown) as a toast, in words (a refusal the app words itself by its kind). */
export function useReportError(): (raw: unknown) => void {
  const t = useT();
  const list = useList();
  const toast = useToast();
  return useCallback(
    (raw: unknown) => {
      toast({ text: errorReason(t, list, toCoreError(raw)) });
    },
    [t, list, toast],
  );
}
