// SPDX-License-Identifier: AGPL-3.0-or-later
// The vault menu (R-3.6.149; docs/proposals/vault-menu.md): the vault's name at the sidebar's top
// is a menu button (the WAI-ARIA menu button pattern, as the projects filter is) with the open
// vaults, "Open recent" (the vaults closed on this device, desktop only), "Open folder…" and
// "Close". Mod+Shift+O opens it. Choosing a vault adds it to the open vaults and brings it into
// view (Q1 (a), assumed 2026-12-03): every list spans it, and choosing an open vault shows its
// notes tree. A plain folder becomes a vault only once the user says so (Q2 (a), MakeVaultDialog
// below).
import { useEffect, useId, useMemo, useState } from "react";
import type { VaultSummary } from "../core/types";
import { useT } from "../i18n/useT";
import { usePlatform } from "../platform/PlatformProvider";
import { formatHash, type Route } from "../routing/routes";
import { useAppState, type MakeVault } from "./AppState";
import { go } from "./go";
import type { MenuItem } from "./Menu";
import { ChoiceDialog } from "./notes/NotesDialogs";
import { revealInTree } from "./notes/reveal";
import type { ShortcutLabel } from "./Sidebar";
import { AnchoredMenu, anchorOf } from "./ui/AnchoredPopover";

/** The vault a route shows: the one it names, or the only one open; none for "All vaults". */
export function vaultInView(route: Route, vaults: readonly VaultSummary[]): VaultSummary | undefined {
  if (vaults.length === 1) return vaults[0];
  const named = "vault" in route ? route.vault : undefined;
  return named === undefined ? undefined : vaults.find((v) => v.id === named);
}

export function VaultMenu({
  route,
  open,
  onOpenChange,
  shortcut,
}: {
  readonly route: Route;
  /** Open as the shell says: its button, or Mod+Shift+O. */
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly shortcut: ShortcutLabel;
}) {
  const t = useT();
  const platform = usePlatform();
  const { vaults, openFolder, openBrowserVault, closeVault, recent, openRecent, clearRecent, refreshRecent } = useAppState();
  // Whether each recent vault can be reached is read again as the menu opens: a drive unplugged
  // since it closed shows as out of reach.
  useEffect(() => {
    if (open) refreshRecent();
  }, [open, refreshRecent]);
  // The button as state, not a ref: the menu hangs from it while rendering.
  const [button, setButton] = useState<HTMLButtonElement | null>(null);
  const inside = useMemo(() => ({ current: button }), [button]);
  const menuId = useId();
  if (vaults === null) return null;
  const list = vaults;
  const shown = vaultInView(route, list);
  // With none open (the last one closed) it stays, to open one again from Open recent.
  const name = list.length === 0 ? t("vaultMenu.none") : (shown?.name ?? t("search.allVaults"));
  // Ways to open another vault: the folder dialog, and on the web the browser's own storage
  // while no vault lives there.
  const opening: MenuItem[] = [
    ...(platform.canPickFolder ? [{ key: "openFolder", label: t("vault.open"), onSelect: () => void openFolder() }] : []),
    ...(platform.browserStorage && !list.some((v) => v.location.kind === "browser") ? [{ key: "browser", label: t("vault.useBrowser"), onSelect: () => void openBrowserVault() }] : []),
  ];
  const listed: MenuItem[] = [
    // The open vaults, the one in view checked; choosing one shows its notes.
    ...list.map(
      (v, i): MenuItem => ({
        key: `vault:${v.id}`,
        label: v.name,
        group: "vaults",
        checked: v.id === shown?.id,
        ...(i === 0 ? { heading: t("vaultMenu.open") } : {}),
        onSelect: () => {
          // The Notes place with this vault in view (named on the route, so the button names it,
          // its item is checked and Close is offered for it), its tree shown with the first row focused.
          go(formatHash({ section: "notes", vault: v.id }));
          revealInTree(v.id, "");
        },
      }),
    ),
    // "Open recent": newest first, each with its folder; one out of reach is dimmed, never opened.
    ...recent.map(
      (r, i): MenuItem => ({
        key: `recent:${r.path}`,
        label: r.name,
        detail: r.reachable ? r.path : t("settings.unavailable", { path: r.path }),
        ...(r.reachable ? {} : { disabled: true }),
        ...(i === 0 ? { separator: true, heading: t("vaultMenu.recent") } : {}),
        onSelect: () => void openRecent(r.path),
      }),
    ),
    ...(recent.length > 0 ? [{ key: "clearRecent", label: t("vaultMenu.clearRecent"), onSelect: () => void clearRecent() }] : []),
    ...opening.map((item, i) => (i === 0 ? { ...item, separator: true } : item)),
    ...(shown === undefined ? [] : [{ key: "close", label: t("vaultMenu.close", { name: shown.name }), separator: true, onSelect: () => void closeVault(shown) }]),
  ];
  // No line above the first item (no vault open: Open recent or Open folder… comes first).
  const items = listed.map((item, i) => (i === 0 ? { ...item, separator: false } : item));
  if (items.length === 0) return null;
  return (
    <>
      <button
        ref={setButton}
        type="button"
        className="sidebar__vault"
        aria-label={list.length === 0 ? name : t("vaultMenu.button", { name })}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        aria-keyshortcuts={shortcut.aria}
        title={shortcut.label}
        onClick={() => {
          onOpenChange(!open);
        }}
      >
        <span className="sidebar__vault-name">{name}</span>
        <svg className="sidebar__vault-caret" viewBox="0 0 16 16" aria-hidden="true">
          <path d="M4 6l4 4 4-4" />
        </svg>
      </button>
      {open && button !== null && (
        <AnchoredMenu
          id={menuId}
          anchor={anchorOf(button)}
          label={t("vaultMenu.label")}
          items={items}
          inside={inside}
          onClose={(refocus) => {
            onOpenChange(false);
            if (refocus) button.focus();
          }}
        />
      )}
    </>
  );
}

/**
 * The question before a picked plain folder becomes a vault (R-3.6.149, Q2 (a), assumed
 * 2026-12-03), wherever it was picked: the vault menu, the one field and Settings. Cancel leaves
 * the folder untouched.
 */
export function MakeVaultDialog({ ask }: { readonly ask: MakeVault }) {
  const t = useT();
  return (
    <ChoiceDialog
      title={t("vaultMenu.makeTitle", { name: ask.name })}
      onClose={ask.cancel}
      body={() => <p>{t("vaultMenu.makeBody")}</p>}
      action={
        <button type="button" className="button button--primary" onClick={ask.confirm}>
          {t("vaultMenu.makeConfirm")}
        </button>
      }
    />
  );
}
