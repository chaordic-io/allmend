// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.95: the Recommended setup help page, linked from Settings → Agents and the Connect
// dialog's sandbox help; it claims only what is built.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { render, screen } from "@testing-library/react";
import { IntlProvider } from "react-intl";
import { describe, expect, it } from "vitest";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { AgentsHelp, RUN_AS_YOU } from "./AgentsHelp";

describe("R-3.6.95: Recommended setup for agents", () => {
  it("says why, what it protects and doesn't, and how, naming the app's own labels", () => {
    render(
      <IntlProvider locale="en-US" messages={en}>
        <AgentsHelp />
      </IntlProvider>,
    );
    for (const h of ["help.agents.why.title", "help.agents.protects.title", "help.agents.how.title"] as const) {
      expect(screen.getByRole("heading", { name: en[h] })).toBeInTheDocument();
    }
    // The run-as-yourself flags, the ones the Connect dialog's sandbox help and check give.
    expect(screen.getByText(RUN_AS_YOU.docker)).toBeInTheDocument();
    expect(screen.getByText(RUN_AS_YOU.podman)).toBeInTheDocument();
    // The labels it names are the UI's own.
    expect(screen.getByText(`In Settings → Agents, connect the agent with “${en["connect.how.sandbox"]}”, then run “${en["connect.checkConnection"]}”.`)).toBeInTheDocument();
    expect(screen.getByText(/shows under Changes, with Undo\.$/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Settings → Agents" })).toHaveAttribute("href", "#/settings");
  });

  it("is the one place the run-as-yourself flags are written: the Connect messages take them as arguments", () => {
    const dir = join(import.meta.dirname, "../../i18n/locales");
    for (const file of readdirSync(dir).filter((f) => f.endsWith(".json"))) {
      const messages = JSON.parse(readFileSync(join(dir, file), "utf8")) as Record<string, string>;
      for (const key of ["connect.probe.owner.fix", "connect.help.linux.body"]) {
        const text = messages[key] ?? "";
        expect(text, `${file} ${key}`).toContain("{docker}");
        expect(text, `${file} ${key}`).toContain("{podman}");
        expect(text, `${file} ${key}`).not.toContain("--user");
        expect(text, `${file} ${key}`).not.toContain("keep-id");
      }
    }
  });

  it("claims only what is built: no generated sandbox, no network allowlist", () => {
    const text = Object.entries(en)
      .filter(([k]) => k.startsWith("help.agents."))
      .map(([, v]) => v)
      .join(" ")
      .toLowerCase();
    for (const claim of ["allowlist", "generat", "firewall", "proxy"]) expect(text).not.toContain(claim);
  });

  it("is written for the market", () => {
    render(
      <IntlProvider locale="de-DE" messages={de}>
        <AgentsHelp />
      </IntlProvider>,
    );
    expect(screen.getByText(`Verbinde den Agenten unter Einstellungen → Agenten mit „${de["connect.how.sandbox"]}“ und führe dann „${de["connect.checkConnection"]}“ aus.`)).toBeInTheDocument();
  });
});
