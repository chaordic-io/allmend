// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, VaultId, VaultSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createFakeCore, okResult, VAULT } from "../../test/fakeCore";
import { renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { localDate } from "../tasks/dates";

const DAILY = "daily/2026-11-30.md" as NotePath;

/** The app on the Notes tab, the core answering `open_daily_note` with `path`. */
async function setup(vaults: VaultSummary[] = [VAULT], path: NotePath = DAILY) {
  window.location.hash = "#/notes";
  const core = createFakeCore({ vaults });
  core.result = (ops) => (ops.some((op) => op.kind === "open_daily_note") ? okResult({ created: path, changes: ["c-daily"] }) : okResult());
  const view = renderApp({ core });
  const row = await screen.findByRole("button", { name: en["daily.title"] });
  return { ...view, core, row };
}

const dailyOps = (core: ReturnType<typeof createFakeCore>) => core.applied.flatMap((a) => a.ops.filter((op) => op.kind === "open_daily_note").map((op) => ({ vault: a.vault, op })));

describe("R-3.6.103: Today's note", () => {
  it("is a row at the top of the Notes tab, above Recent, that opens the note for the device's today", async () => {
    const { core, row } = await setup();
    // The Notes tab's first group: above Recent and the notes tree.
    expect(document.querySelector(".sidebar__notes .sidebar__group")).toBe(row.closest(".sidebar__group"));
    await userEvent.click(row);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/daily/2026-11-30.md");
    });
    expect(dailyOps(core)).toEqual([{ vault: VAULT.id, op: { kind: "open_daily_note", date: localDate(new Date()) } }]);
    await settle();
  });

  it("is a command in the one field with its shortcut, Mod+Shift+D, which also opens it from anywhere", async () => {
    const { core } = await setup();
    act(() => {
      window.location.hash = "#/today";
    });
    await screen.findByRole("heading", { level: 1, name: en["nav.today"] });
    fireEvent.keyDown(window, { key: "k", code: "KeyK", ctrlKey: true });
    await userEvent.type(await screen.findByRole("combobox"), `>${en["daily.title"]}`);
    const option = screen.getByRole("option", { name: new RegExp(en["daily.title"], "u") });
    expect(option).toHaveTextContent("Ctrl+Shift+D");
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/daily/2026-11-30.md");
    });
    act(() => {
      window.location.hash = "#/inbox";
    });
    fireEvent.keyDown(window, { key: "D", code: "KeyD", ctrlKey: true, shiftKey: true });
    await waitFor(() => {
      expect(dailyOps(core)).toHaveLength(2);
    });
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/daily/2026-11-30.md");
    });
    await settle();
  });

  it("names the vault in the address when several are open, and opens the one new things go to", async () => {
    const second: VaultSummary = { ...VAULT, id: "v-work" as VaultId, name: "Work" };
    const { core, row } = await setup([VAULT, second]);
    await userEvent.click(row);
    await waitFor(() => {
      expect(window.location.hash).toBe(`#/notes/daily/2026-11-30.md?vault=${VAULT.id}`);
    });
    expect(dailyOps(core).map((o) => o.vault)).toEqual([VAULT.id]);
    await settle();
  });

  it("says when config.toml's daily note path isn't valid, and why any other failure happened", async () => {
    const { core, row } = await setup();
    core.failNext("applyOps", new CoreError("invalid", "`daily_note = \"daily/{date}.md\"` has `{date}`", "daily_note"));
    await userEvent.click(row);
    expect(await screen.findByText(en["daily.invalidPattern"])).toBeInTheDocument();
    expect(window.location.hash).toBe("#/notes");
    core.failNext("applyOps", new CoreError("io", "disk full"));
    await userEvent.click(row);
    const toast = await screen.findByText(new RegExp(en["daily.failed"].replace(" {reason}", ""), "u"));
    expect(toast.textContent).toContain(en["error.io"]);
    await settle();
  });
});
