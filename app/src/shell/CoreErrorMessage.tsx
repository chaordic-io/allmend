// How a core error is told to the user: in words from the catalogue (errors.ts), as an alert in
// place or as a toast. One place to change how errors are worded or announced.
import { useCallback } from "react";
import { toCoreError, type CoreError, type CoreErrorCode } from "../core/errors";
import { useList, useT } from "../i18n/useT";
import { ERROR_MESSAGES, errorReason } from "./errors";
import { useToast } from "./Toast";

/** A core error in words, as an alert where it happened. */
export function CoreErrorMessage({ error }: { readonly error: CoreError | CoreErrorCode }) {
  const t = useT();
  const code = typeof error === "string" ? error : error.code;
  return (
    <p className="section__status section__status--error" role="alert">
      {t(ERROR_MESSAGES[code])}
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
