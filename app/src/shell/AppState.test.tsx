// SPDX-License-Identifier: AGPL-3.0-or-later
import { renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import type { VaultId, VaultSummary } from "../core/types";
import { VAULT } from "../test/fakeCore";
import { appStateOf } from "../test/render";
import { AppStateProvider, useInVault } from "./AppState";

describe("useInVault", () => {
  const render = (vaults: readonly VaultSummary[]) => {
    const value = { ...appStateOf(VAULT), vaults };
    const wrapper = ({ children }: { readonly children: ReactNode }) => <AppStateProvider value={value}>{children}</AppStateProvider>;
    return renderHook(() => useInVault(), { wrapper });
  };

  it("names the vault only while several are open", () => {
    expect(render([VAULT]).result.current("v-other")).toEqual({});
    expect(render([VAULT, { ...VAULT, id: "v-other" as VaultId }]).result.current("v-other")).toEqual({ vault: "v-other" });
  });

  // The link openers built on it keep their identity, so the editor doesn't republish its link
  // commands on every render (NoteEditor's one-field link commands, R-3.6.97).
  it("keeps the same function across renders", () => {
    const { result, rerender } = render([VAULT]);
    const first = result.current;
    rerender();
    expect(result.current).toBe(first);
  });
});
