// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings → About (R-3.6.145): the licence line AGPL-3.0 §5(d) asks the app to show ("Appropriate
// Legal Notices", which a fork keeps), where the source code is (the repository in the crates'
// metadata) and, on the desktop, the third-party licences the bundle carries.
import { useId } from "react";
import { toCoreError } from "../../core/errors";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";
import { REPOSITORY_URL } from "../../product";
import { ERROR_MESSAGES } from "../errors";
import { useOpenWebLink } from "../openLink";
import { useToast } from "../Toast";

export function AboutSection() {
  const t = useT();
  const platform = usePlatform();
  const openWebLink = useOpenWebLink();
  const toast = useToast();
  const headingId = useId();
  const openNotices = platform.openThirdPartyNotices;
  return (
    <section className="settings__section" aria-labelledby={headingId}>
      <h2 id={headingId}>{t("menu.about")}</h2>
      <p>{t("about.licence")}</p>
      <p className="settings__links">
        <a
          href={REPOSITORY_URL}
          onClick={(event) => {
            // Opened in the system's browser, never in the app's window (R-3.6.13).
            event.preventDefault();
            openWebLink(REPOSITORY_URL);
          }}
        >
          {t("about.source")}
        </a>
        {openNotices !== undefined && (
          <button
            type="button"
            className="button"
            onClick={() => {
              openNotices().catch((raw: unknown) => {
                const { code } = toCoreError(raw);
                // A build that isn't bundled carries none (R-3.6.145): said as such, not as an error.
                toast({ text: code === "notFound" ? t("about.noticesMissing") : t("about.noticesFailed", { reason: t(ERROR_MESSAGES[code]) }) });
              });
            }}
          >
            {t("about.notices")}
          </button>
        )}
      </p>
    </section>
  );
}
