// What the focused thing offers (a table's commands, R-3.6.65) is published on every parse while a
// cell is active; only the open field (R-3.6.54) follows it, so the shell and its panes are not
// re-rendered by it (regression: every keystroke in a table cell re-rendered the whole shell).
import { act, screen, within } from "@testing-library/react";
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
});
