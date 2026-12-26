// SPDX-License-Identifier: AGPL-3.0-or-later
// The ways in to a vault (docs/proposals/open-vaults-and-unknown-projects.md §3 "Ways in", owner
// 2026-12-26): one list, shown alike by the start page's empty state, the vault menu and
// Settings → Vaults, so the three never differ (R-3.12.12, R-3.4.34):
// - Open folder… where a folder can be picked (desktop; Chromium on the web);
// - Open from server… where the platform has accounts and one is signed in to, with its New
//   vault; else Sign in to a server in its place (on the web, the server that serves the app).
//   Neither on a web build no server serves, nor in a browser that keeps no files (the web
//   downloads a server vault into its own storage). Signed in there, Open from server opens at
//   once (the product owner, 2026-12-26), wherever the list is shown;
// - Keep a vault in this browser on the web, while no vault lives there.
import { useCallback, useState, type ReactNode } from "react";
import { useT } from "../i18n/useT";
import type { AccountsApi } from "../platform/accounts";
import { toAccountsFailure } from "../platform/accounts";
import type { PlatformApi } from "../platform/api";
import { usePlatform } from "../platform/PlatformProvider";
import { useAppState } from "./AppState";
import { SignInDialog } from "./settings/Accounts";
import { accountsChanged, useAccountsRevision } from "./settings/accountsRevision";
import { OpenFromServerDialog } from "./settings/VaultSync";
import { useLoad } from "./useLoad";

/** One way in, as a button or a menu item. */
export interface VaultOpener {
  readonly key: "openFolder" | "openFromServer" | "signIn" | "browser";
  readonly label: string;
  readonly onSelect: () => void;
}

/**
 * The accounts the server choice (Open from server, or Sign in to a server) uses, where it shows:
 * the web keeps a server vault in its own storage, so none where the browser keeps no files.
 */
export function serverChoiceOf(platform: PlatformApi): AccountsApi | undefined {
  return platform.accounts !== undefined && (platform.accounts.fixedServer === undefined || platform.browserStorage) ? platform.accounts : undefined;
}

/** The ways in, and the dialogs they open: rendered by whoever shows them, so a menu that closes leaves its dialog open. */
export function useVaultOpeners(): { readonly openers: readonly VaultOpener[]; readonly dialogs: ReactNode } {
  const t = useT();
  const platform = usePlatform();
  const { vaults, openFolder, openBrowserVault } = useAppState();
  const api = serverChoiceOf(platform);
  // Read again after every sign-in and sign-out, wherever it happened (Settings → Accounts too).
  const revision = useAccountsRevision();
  const accounts = useLoad(() => (api === undefined ? Promise.resolve([]) : api.list()), [api, revision], toAccountsFailure);
  const [dialog, setDialog] = useState<"openFromServer" | "signIn" | null>(null);
  const close = useCallback(() => {
    setDialog(null);
  }, []);
  // Not known yet: neither, so a signed-in user is never offered a sign-in for a moment. Not
  // readable: signing in stays at hand.
  const signedIn = accounts.status === "ready" ? accounts.value.some((a) => a.signedIn) : accounts.status === "error" ? false : null;
  const openers: VaultOpener[] = [
    ...(platform.canPickFolder ? [{ key: "openFolder" as const, label: t("vault.open"), onSelect: () => void openFolder() }] : []),
    ...(api === undefined || signedIn === null
      ? []
      : signedIn
        ? [{ key: "openFromServer" as const, label: t("vaultSync.openFromServer"), onSelect: () => { setDialog("openFromServer"); } }]
        : [{ key: "signIn" as const, label: t("accounts.signInToServer"), onSelect: () => { setDialog("signIn"); } }]),
    ...(platform.browserStorage && !(vaults ?? []).some((v) => v.location.kind === "browser") ? [{ key: "browser" as const, label: t("vault.useBrowser"), onSelect: () => void openBrowserVault() }] : []),
  ];
  const dialogs =
    api === undefined ? null : dialog === "openFromServer" ? (
      <OpenFromServerDialog api={api} onClose={close} />
    ) : dialog === "signIn" ? (
      <SignInDialog
        api={api}
        server={api.fixedServer ?? ""}
        onClose={close}
        // Signed in to open a vault from the server: Open from server opens at once.
        onSignedIn={() => {
          setDialog("openFromServer");
          accountsChanged();
        }}
      />
    ) : null;
  return { openers, dialogs };
}

/** The ways in as buttons, the first one primary: the start page's empty state and Settings → Vaults, each laying them out in its `className`. */
export function VaultOpeners({ className }: { readonly className: string }) {
  const { openers, dialogs } = useVaultOpeners();
  return (
    <>
      {openers.length > 0 && (
        <div className={className}>
          {openers.map((opener, i) => (
            <button key={opener.key} type="button" className={`button${i === 0 ? " button--primary" : ""}`} onClick={opener.onSelect}>
              {opener.label}
            </button>
          ))}
        </div>
      )}
      {dialogs}
    </>
  );
}
