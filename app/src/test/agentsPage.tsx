// SPDX-License-Identifier: AGPL-3.0-or-later
// The Agents page's providers for its tests (AgentsView, Activity): the core, a desktop platform,
// toasts, the app's state over "All vaults" and the shared agents.
import type { ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { CoreProvider } from "../core/CoreProvider";
import type { VaultSummary } from "../core/types";
import en from "../i18n/locales/en-US.json";
import { PlatformProvider } from "../platform/PlatformProvider";
import { AppStateProvider } from "../shell/AppState";
import { SharedAgents } from "../shell/agents/SharedAgents";
import { ToastProvider } from "../shell/Toast";
import { VAULT, type FakeCore } from "./fakeCore";
import { appStateOf, createFakePlatform } from "./render";

export interface AgentsPageOptions {
  readonly vaults?: readonly VaultSummary[];
  readonly bump?: () => void;
  readonly locale?: { readonly tag: string; readonly messages: Record<string, string> };
}

export function agentsPage(core: FakeCore, children: ReactNode, { vaults = [VAULT], bump = () => undefined, locale = { tag: "en-US", messages: en } }: AgentsPageOptions = {}) {
  const state = { ...appStateOf(VAULT, { kind: "all" }), vaults, bump };
  return (
    <IntlProvider locale={locale.tag} messages={locale.messages}>
      <CoreProvider core={core}>
        <PlatformProvider platform={createFakePlatform()}>
          <ToastProvider>
            <AppStateProvider value={state}>
              <SharedAgents>{children}</SharedAgents>
            </AppStateProvider>
          </ToastProvider>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>
  );
}
