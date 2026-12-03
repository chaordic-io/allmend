// SPDX-License-Identifier: AGPL-3.0-or-later
// The Recommended setup help page (R-3.6.95; docs/proposals/agents-in-the-app.md §3.4.5): why an
// agent is best run in a sandbox of your own, what that protects and what it doesn't, and how. It
// claims only what is built: bring your own sandbox (decision
// 2026-11-29-sandboxed-agents-mean-bring-your-own-sandbox-no-generated-sa), no generated sandbox, no
// network allowlist.
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { CLI_NAME } from "../../product";

/** The commands that run a container as your own user, as Settings' sandbox help gives them (R-3.6.88). */
export const RUN_AS_YOU = { docker: '--user "$(id -u):$(id -g)"', podman: "--userns=keep-id" } as const;

const TOOL_NAMES = { docker: "Docker", podman: "Podman" } as const;

/**
 * The page's text; `settingsLink` false leaves out the link to Settings, inside the Connect dialog
 * (which is opened from there). `sectionLevel` is the heading level of its sections: 2 on its own
 * page, 4 inside the dialog, under the step's h3 (WCAG 1.3.1).
 */
export function AgentsHelp({ settingsLink = true, sectionLevel = 2 }: { readonly settingsLink?: boolean; readonly sectionLevel?: 2 | 4 }) {
  const t = useT();
  const Section = sectionLevel === 4 ? "h4" : "h2";
  const place = `${t("settings.title")} → ${t("agents.title")}`;
  return (
    <article className="help">
      <p>{t("help.agents.intro", { cli: CLI_NAME })}</p>
      <Section>{t("help.agents.why.title")}</Section>
      <p>{t("help.agents.why.body")}</p>
      <Section>{t("help.agents.protects.title")}</Section>
      <ul>
        <li>{t("help.agents.protects.outside")}</li>
        <li>{t("help.agents.protects.inside", { changes: t("nav.changes"), undo: t("changes.undo") })}</li>
        <li>{t("help.agents.protects.model")}</li>
      </ul>
      <Section>{t("help.agents.how.title")}</Section>
      <ol>
        <li>{t("help.agents.how.install")}</li>
        <li>
          {t("help.agents.how.user")}
          <ul>
            {/* Product names and command-line flags, the same in every language. */}
            {(["docker", "podman"] as const).map((tool) => (
              <li key={tool} className="help__command">
                <span>{TOOL_NAMES[tool]}</span>
                <code>{RUN_AS_YOU[tool]}</code>
              </li>
            ))}
          </ul>
        </li>
        <li>{t("help.agents.how.mount")}</li>
        <li>{t("help.agents.how.connect", { place, how: t("connect.how.sandbox"), check: t("connect.checkConnection") })}</li>
      </ol>
      {settingsLink && (
        <p>
          <a href={formatHash({ section: "settings" })}>{place}</a>
        </p>
      )}
    </article>
  );
}
