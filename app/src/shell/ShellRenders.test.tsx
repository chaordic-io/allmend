// SPDX-License-Identifier: AGPL-3.0-or-later
// What the focused thing offers (a table's commands, R-3.6.65) is published on every parse while a
// cell is active; only the open field (R-3.6.54) follows it, so the shell and its panes are not
// re-rendered by it (regression: every keystroke in a table cell re-rendered the whole shell).
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import en from "../i18n/locales/en-US.json";
import { createFakeCore, VAULT } from "../test/fakeCore";
import { renderApp } from "../test/render";
import { publishContextCommands } from "./contextCommands";

const counts = vi.hoisted(() => ({ workspace: 0 }));
vi.mock("./layout/Workspace", () => ({
  Workspace: () => {
    counts.workspace += 1;
    return <section id="main" aria-label="workspace stub" />;
  },
}));

afterEach(() => {
  act(() => {
    publishContextCommands("test", null);
  });
});

const command = (label: string) => ({ id: `test-${label}`, group: "actions" as const, label, run: () => undefined });

describe("R-3.6.54: commands of the focused thing", () => {
  it("publishing them re-renders no pane; the open field lists them as they change", async () => {
    renderApp({ core: createFakeCore({ vaults: [VAULT] }) });
    await screen.findByRole("region", { name: "workspace stub" });
    const before = counts.workspace;
    expect(before).toBeGreaterThan(0);
    act(() => {
      publishContextCommands("test", [command("Insert table row above")]);
      publishContextCommands("test", [command("Insert table row below")]);
    });
    expect(counts.workspace).toBe(before);
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), "table row");
    const actions = () => within(screen.getByRole("group", { name: en["palette.group.actions"] })).getAllByRole("option").map((o) => o.textContent);
    expect(actions()).toEqual(["Insert table row below"]);
    const opened = counts.workspace;
    act(() => {
      publishContextCommands("test", [command("Delete table row")]);
    });
    expect(actions()).toEqual(["Delete table row"]);
    expect(counts.workspace).toBe(opened);
  });

  it("R-3.6.136: lists an unavailable command with why, marked so; choosing it runs nothing and keeps the field open", async () => {
    renderApp({ core: createFakeCore({ vaults: [VAULT] }) });
    await screen.findByRole("region", { name: "workspace stub" });
    const run = vi.fn();
    act(() => {
      publishContextCommands("test", [{ id: "make-into-tasks", group: "actions", label: en["listTasks.command"], disabled: en["listTasks.noList"], run }]);
    });
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), "into tasks");
    const option = within(screen.getByRole("group", { name: en["palette.group.actions"] })).getByRole("option");
    expect(option).toHaveTextContent(`${en["listTasks.command"]}${en["listTasks.noList"]}`);
    expect(option).toHaveAttribute("aria-disabled", "true");
    await userEvent.keyboard("{Enter}");
    // Enter waits for the text's hits (none), then chooses the row: nothing runs.
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)));
    expect(run).not.toHaveBeenCalled();
    expect(screen.getByRole("combobox", { name: en["palette.title"] })).toBeInTheDocument();
    act(() => {
      publishContextCommands("test", [{ id: "make-into-tasks", group: "actions", label: en["listTasks.command"], run }]);
    });
    expect(within(screen.getByRole("group", { name: en["palette.group.actions"] })).getByRole("option")).not.toHaveAttribute("aria-disabled");
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(run).toHaveBeenCalledTimes(1);
    });
  });
});
