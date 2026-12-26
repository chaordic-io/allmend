// SPDX-License-Identifier: AGPL-3.0-or-later
// The print view (R-3.6.52): the print prepared for what is on screen, in a portal at the end of
// the page, hidden on screen; while a print is made it is all there is on paper (styles.css,
// `@media print`). The page footer's "Page" label is a custom property on the root the `@page`
// margin boxes read. Beside it the print bar: "Ready to print" with Print, while a print that was
// not ready loads; in an iOS home-screen web app, why it can't print, with Open in Safari.
import { useEffect, useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { useT } from "../../i18n/useT";
import { useReportError } from "../CoreErrorMessage";
import { cancelPrint, printDrawn, requestPrint, usePrintAsk, usePrintJob, watchPrintIntent, type PrintAsk } from "./printing";
import { PrintHeader } from "./PrintViews";

export function PrintRoot() {
  const t = useT();
  const job = usePrintJob();
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => watchPrintIntent(), []);
  useEffect(() => {
    // Through the CSSOM, which the content security policy allows (no inline style).
    document.documentElement.style.setProperty("--print-page-label", JSON.stringify(t("print.page")));
  }, [t]);
  useLayoutEffect(() => {
    if (job !== null && root.current !== null) printDrawn(job.id, root.current);
  }, [job]);
  return (
    <>
      <PrintBar />
      {job !== null &&
        createPortal(
          <div ref={root} className="print-root" data-testid="print-view">
            <PrintHeader title={job.content.title} vault={job.content.vault} {...(job.content.subtitle === undefined ? {} : { subtitle: job.content.subtitle })} />
            {job.content.body}
          </div>,
          document.body,
        )}
    </>
  );
}

/** The print bar, while a print asks something of the user. */
function PrintBar() {
  const ask = usePrintAsk();
  if (ask === null) return null;
  return <PrintBarShown ask={ask} />;
}

function PrintBarShown({ ask }: { readonly ask: PrintAsk }) {
  const t = useT();
  const report = useReportError();
  const primary = useRef<HTMLElement>(null);
  // The bar's own action takes the focus once it is there, so Enter prints (or opens Safari); the
  // focus goes back where it was when the bar closes.
  useEffect(() => {
    const before = document.activeElement;
    return () => {
      if (before instanceof HTMLElement && before.isConnected && document.activeElement === document.body) before.focus();
    };
  }, []);
  useEffect(() => {
    primary.current?.focus();
  }, [ask]);
  return (
    <section
      className="print-bar"
      aria-label={t("print.bar")}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        cancelPrint();
      }}
    >
      <p className="print-bar__text" role="status">
        {t(ask === "preparing" ? "print.preparing" : ask === "ready" ? "print.ready" : "print.homeScreen")}
      </p>
      {ask === "ready" && (
        <button
          ref={(el) => {
            primary.current = el;
          }}
          type="button"
          className="button button--primary"
          // Straight from the tap: the dialog opens within it (./printing.ts).
          onClick={() => {
            requestPrint(report, false);
          }}
        >
          {t("print.go")}
        </button>
      )}
      {ask === "homeScreen" && (
        // The same place, in Safari, where printing works; a link the user taps opens it there.
        <a
          ref={(el) => {
            primary.current = el;
          }}
          className="button button--primary"
          href={window.location.href}
          target="_blank"
          rel="noopener"
        >
          {t("print.openInSafari")}
        </a>
      )}
      <button type="button" className="button" onClick={cancelPrint}>
        {t(ask === "homeScreen" ? "print.close" : "print.cancel")}
      </button>
    </section>
  );
}
