// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.9, R-3.6.10: one vault's sync in detail, an error worded by its code and a vault that
// never reached its server said so (app-sync §3.4).
import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { SyncStatus } from "../core/types";
import en from "../i18n/locales/en-US.json";
import { I18nProvider } from "../i18n/I18nProvider";
import { SyncDetails } from "./SyncDetails";

function details(status: SyncStatus) {
  const { container } = render(
    <I18nProvider languages={["en-US"]}>
      <SyncDetails status={status} />
    </I18nProvider>,
  );
  return container;
}

describe("SyncDetails", () => {
  it("words an error the server answered by its code, never the shell's English message", async () => {
    const shown = details({ state: "error", code: "remote", message: "HTTP 500 from upstream", lastSync: Date.UTC(2026, 11, 22, 9, 0) });
    expect(await screen.findByText(en["sync.errorRemote"])).toBeInTheDocument();
    expect(shown).not.toHaveTextContent(en["sync.errorOther"]);
    expect(shown).not.toHaveTextContent("HTTP 500");
  });

  it("R-3.4.36: words a refused agent token as that agent's sign-in to renew in Settings → Agents", async () => {
    const shown = details({ state: "error", code: "agentSignIn", message: "the server answered 401 `agent_token_refused`" });
    expect(await screen.findByText(en["sync.errorAgentSignIn"])).toBeInTheDocument();
    expect(shown).not.toHaveTextContent("agent_token_refused");
  });

  it("R-3.6.169: words a round past the storage quota as the vault owner's limit, not as a failure retried later", async () => {
    const shown = details({ state: "error", code: "quota", message: "the server answered 403 `quota_exceeded`" });
    expect(await screen.findByText(en["sync.errorQuota"])).toBeInTheDocument();
    // R-3.8.21: the quota is the vault owner's, so a member is not told their own account is full.
    expect(en["sync.errorQuota"]).toMatch(/^The account that owns this vault /);
    expect(shown).not.toHaveTextContent(en["sync.errorOther"]);
    expect(shown).not.toHaveTextContent("quota_exceeded");
  });

  it("words any other error as the general one", async () => {
    const shown = details({ state: "error", code: "io", message: "disk full" });
    expect(await screen.findByText(en["sync.errorOther"])).toBeInTheDocument();
    expect(shown).not.toHaveTextContent(en["sync.errorRemote"]);
    expect(shown).not.toHaveTextContent("disk full");
  });

  it("says a vault on a server that never reached it isn't synced yet, and says nothing of it for a vault on this device only", async () => {
    render(
      <I18nProvider languages={["en-US"]}>
        <section aria-label="Team">
          <SyncDetails status={{ state: "syncing", server: "https://sync.example.com" }} />
        </section>
        <section aria-label="Personal">
          <SyncDetails status={{ state: "local" }} />
        </section>
      </I18nProvider>,
    );
    expect(await within(screen.getByRole("region", { name: "Team" })).findByText(en["sync.neverSynced"])).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Personal" })).not.toHaveTextContent(en["sync.neverSynced"]);
  });
});
