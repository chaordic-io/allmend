// SPDX-License-Identifier: AGPL-3.0-or-later
// The vault menu (R-3.6.149; docs/proposals/vault-menu.md): the vault's name at the sidebar's top
// is a menu button (the WAI-ARIA menu button pattern, as the projects filter is) with the open
// vaults, "Open recent" (the vaults closed on this device, desktop only), the ways in to a vault
// (VaultOpeners: "Open folder…", "Open from server…" or "Sign in to a server", "Keep a vault in
// this browser"; docs/proposals/open-vaults-and-unknown-projects.md §3) and "Close". Mod+Shift+O opens it. Opening a vault adds it to the open vaults (Q1 (a), assumed
// 2026-12-03). With several open, it chooses "All vaults" or one vault, and the choice holds in
// every place and across restarts (assumed 2026-12-07,
// docs/decisions/2026-12-07-the-vault-chosen-in-the-vault-menu-applies-to-every-view-and.md).
// A plain folder becomes a vault only once the user says so (Q2 (a), MakeVaultDialog below).
import { useEffect, useId, useMemo, useState } from "react";
import type { VaultId, VaultSummary } from "../core/types";
import { useT } from "../i18n/useT";
import { formatHash, type Route } from "../routing/routes";
import { useAppState, type MakeVault } from "./AppState";
import { go } from "./go";
import type { MenuItem } from "./Menu";
import { ChoiceDialog } from "./notes/NotesDialogs";
import { revealInTree } from "./notes/reveal";
import type { ShortcutLabel } from "./Sidebar";
import { AnchoredMenu, anchorOf } from "./ui/AnchoredPopover";
import { useVaultOpeners } from "./VaultOpeners";

/** The vault of the item a route shows (a note, a file, a view note, a project page): the one it names, else the first open; none for a place. */
function itemVault(route: Route, vaults: readonly VaultSummary[]): string | undefined {
  const first = vaults[0]?.id;
  if (route.section === "notes" || route.section === "views") return route.path === undefined ? undefined : (route.vault ?? first);
  if (route.section === "projects") return route.key === undefined ? undefined : (route.vault ?? first);
  return undefined;
}

/**
 * The vault a route makes the chosen one (R-3.6.149, assumed 2026-12-07), so the menu never
 * contradicts what is shown: an item of another open vault than the chosen one (a link, a search
 * hit, another tab), or the Notes place naming one (`#/notes?vault=<id>`, review question
 * app-ui#8). Undefined when the choice stays: one vault open, "All vaults" chosen for an item, or
 * a vault that isn't open.
 */
export function vaultToChoose(route: Route, vaults: readonly VaultSummary[], chosen: VaultSummary | null): VaultId | undefined {
  if (vaults.length < 2) return undefined;
  const named = route.section === "notes" && route.path === undefined ? route.vault : chosen === null ? undefined : itemVault(route, vaults);
  const vault = vaults.find((v) => v.id === named);
  return vault === undefined || vault.id === chosen?.id ? undefined : vault.id;
}

/** Whether the shown route is an item of a vault other than `id`: choosing `id` then leaves it for the Notes place. */
function showsOther(route: Route, vaults: readonly VaultSummary[], id: string): boolean {
  const vault = itemVault(route, vaults);
  return vault !== undefined && vault !== id;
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
  const { vaults, chosen, choose, closeVault, recent, openRecent, clearRecent, refreshRecent } = useAppState();
  // Its dialogs (Open from server, Sign in) are drawn here: they stay open as the menu closes.
  const { openers, dialogs } = useVaultOpeners();
  // Whether each recent vault can be reached is read again as the menu opens: a drive unplugged
  // since it closed shows as out of reach.
  useEffect(() => {
    if (open) refreshRecent();
  }, [open, refreshRecent]);
  // The button as state, not a ref: the menu hangs from it while rendering.
  const [button, setButton] = useState<HTMLButtonElement | null>(null);
  const inside = useMemo(() => ({ current: button }), [button]);
  const menuId = useId();
  if (vaults === null) return dialogs;
  const list = vaults;
  // The vault in view: the only one open, or the chosen one; none for "All vaults".
  const shown = list.length === 1 ? list[0] : (chosen ?? undefined);
  // With none open (the last one closed) it stays, to open one again from Open recent.
  const name = list.length === 0 ? t("vaultMenu.none") : (shown?.name ?? t("search.allVaults"));
  const several = list.length > 1;
  /** Shows a vault's notes tree, its first row focused: from the Notes place, or (one vault open) wherever the menu was opened. */
  const showTree = (id: string) => {
    if (route.section !== "notes" || route.path !== undefined) go(formatHash({ section: "notes" }));
    revealInTree(id, "");
  };
  // Close “<name>” for the vault in view; with "All vaults", one for each open vault.
  const closing = shown === undefined ? list : [shown];
  // Ways to open another vault, as the start page and Settings → Vaults offer them (VaultOpeners).
  const opening: MenuItem[] = openers.map((o) => ({ key: o.key, label: o.label, onSelect: o.onSelect }));
  const listed: MenuItem[] = [
    // With several open, "All vaults" first: every list spans them (R-3.6.30).
    ...(several
      ? [
          {
            key: "vault:all",
            label: t("search.allVaults"),
            group: "vaults",
            checked: shown === undefined,
            heading: t("vaultMenu.open"),
            onSelect: () => {
              choose(null);
            },
          },
        ]
      : []),
    // The open vaults, the one in view checked. Choosing one makes it the vault every place shows
    // (R-3.6.149, assumed 2026-12-07): the place stays, unless it shows another vault's item, which
    // gives way to the chosen vault's notes tree; with one open, choosing it shows its notes tree.
    ...list.map(
      (v, i): MenuItem => ({
        key: `vault:${v.id}`,
        label: v.name,
        group: "vaults",
        checked: v.id === shown?.id,
        ...(i === 0 && !several ? { heading: t("vaultMenu.open") } : {}),
        onSelect: () => {
          if (several) choose(v.id);
          // The Notes place itself only reveals the tree; a note of the vault chosen stays open.
          if (!several || (route.section === "notes" && route.path === undefined) || showsOther(route, list, v.id)) showTree(v.id);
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
    // Closing keeps every file and puts the vault first in Open recent; a closed chosen vault gives way to "All vaults".
    ...closing.map((v, i): MenuItem => ({ key: `close:${v.id}`, label: t("vaultMenu.close", { name: v.name }), ...(i === 0 ? { separator: true } : {}), onSelect: () => void closeVault(v) })),
  ];
  // No line above the first item (no vault open: Open recent or Open folder… comes first).
  const items = listed.map((item, i) => (i === 0 ? { ...item, separator: false } : item));
  if (items.length === 0) return dialogs;
  return (
    <>
      {dialogs}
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
 * the folder untouched. "Add starter templates", ticked at first, says whether the vault gets them;
 * unticked it gets no templates folder at all (owner, 2026-12-10).
 */
export function MakeVaultDialog({ ask }: { readonly ask: MakeVault }) {
  const t = useT();
  const hintId = useId();
  const [starters, setStarters] = useState(true);
  return (
    <ChoiceDialog
      title={t("vaultMenu.makeTitle", { name: ask.name })}
      onClose={ask.cancel}
      body={() => (
        <>
          <p>{t("vaultMenu.makeBody")}</p>
          <label className="dialog__check">
            <input
              type="checkbox"
              checked={starters}
              aria-describedby={hintId}
              onChange={(event) => {
                setStarters(event.target.checked);
              }}
            />
            {t("template.addStarters")}
          </label>
          <p id={hintId} className="dialog__note">
            {t("vaultMenu.makeStartersHint")}
          </p>
        </>
      )}
      action={
        <button
          type="button"
          className="button button--primary"
          onClick={() => {
            ask.confirm(starters);
          }}
        >
          {t("vaultMenu.makeConfirm")}
        </button>
      }
    />
  );
}
