// SPDX-License-Identifier: AGPL-3.0-or-later
// The print view (R-3.6.52): the print being made, in a portal at the end of the page, hidden on
// screen; in print it is all there is (styles.css, `@media print`). The page footer's "Page"
// label is a custom property on the root the `@page` margin boxes read.
import { useEffect, useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { useT } from "../../i18n/useT";
import { endPrint, printDrawn, usePrintJob } from "./printing";
import { PrintHeader } from "./PrintViews";

export function PrintRoot() {
  const t = useT();
  const job = usePrintJob();
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const done = () => {
      endPrint();
    };
    window.addEventListener("afterprint", done);
    return () => {
      window.removeEventListener("afterprint", done);
    };
  }, []);
  useEffect(() => {
    // Through the CSSOM, which the content security policy allows (no inline style).
    document.documentElement.style.setProperty("--print-page-label", JSON.stringify(t("print.page")));
  }, [t]);
  useLayoutEffect(() => {
    if (job !== null && root.current !== null) printDrawn(job.id, root.current);
  }, [job]);
  if (job === null) return null;
  return createPortal(
    <div ref={root} className="print-root" data-testid="print-view">
      <PrintHeader title={job.content.title} vault={job.content.vault} {...(job.content.subtitle === undefined ? {} : { subtitle: job.content.subtitle })} />
      {job.content.body}
    </div>,
    document.body,
  );
}
