// SPDX-License-Identifier: AGPL-3.0-or-later
// "Print…" and "Save as PDF…" (R-3.6.52): both open the system's print dialog, where saving as
// PDF is one of the destinations on every platform; a print that can't be made says why.
import { useCallback } from "react";
import { useT } from "../../i18n/useT";
import { useReportError } from "../CoreErrorMessage";
import { startPrint } from "./printing";

export function usePrint(): () => void {
  const report = useReportError();
  return useCallback(() => {
    startPrint().catch(report);
  }, [report]);
}

/** The two menu items, for a note's and a task list's "…" menu. */
export function usePrintItems(): readonly { readonly key: string; readonly label: string; readonly onSelect: () => void }[] {
  const t = useT();
  const print = usePrint();
  return [
    { key: "print", label: t("print.print"), onSelect: print },
    { key: "pdf", label: t("print.savePdf"), onSelect: print },
  ];
}
