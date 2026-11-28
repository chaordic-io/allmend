import { act, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { DateValueText, PlainDate, VaultId, VaultSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { task, VAULT } from "../../test/fakeCore";
import { ready, renderApp } from "../../test/render";

const TEAM: VaultSummary = { id: "v-team" as VaultId, name: "Team", location: { kind: "folder", path: "/home/me/Team" }, week_start: "monday", statuses: ["In progress", "Blocked", "Waiting"] };

describe("R-3.6.31: an \"All vaults\" list with a vault whose query fails", () => {
  it("names that vault and its error above the other vaults' tasks", async () => {
    window.location.hash = "#/today";
    const core = createDemoCore({ conflicts: false });
    core.data.vaults.push(TEAM);
    core.data.failedIn["today"] = [{ vault: TEAM.id, error: { kind: "unknown_key", start: 0, end: 3 } }];
    renderApp({ core });
    await ready();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(`In Team, this query doesn’t work: ${en["query.unknown_key"]}`);
    // The other vault's tasks are still listed.
    const plain = core.data.tasks["today"]?.find((t) => t.title_marks.length === 0);
    expect(plain?.vault).toBe(VAULT.id);
    expect(await screen.findByText(plain?.title ?? "")).toBeInTheDocument();
  });

  it("R-3.6.32: loads the list again when the device's time zone changes", async () => {
    window.location.hash = "#/today";
    const core = createDemoCore({ conflicts: false });
    renderApp({ core });
    await ready();
    const plain = core.data.tasks["today"]?.find((t) => t.title_marks.length === 0);
    expect(await screen.findByText(plain?.title ?? "")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    core.data.failedIn["today"] = [{ vault: TEAM.id }];
    act(() => {
      core.emit({ kind: "timeZoneChanged" });
    });
    // Unknown vault, no error kind: its id and the general message.
    expect(await screen.findByRole("alert")).toHaveTextContent(`In v-team, this query doesn’t work: ${en["query.invalid"]}`);
  });
});

describe("R-3.1.62: a row's time follows the device's zone", () => {
  it("shows the core's reading of a UTC time and the new one after the zone changes", async () => {
    window.location.hash = "#/upcoming";
    const core = createDemoCore({ conflicts: false });
    const stored = "2026-12-01T12:00Z" as DateValueText;
    // What the core answers in Berlin, then in New York (it reads the stored value in the zone).
    core.data.tasks["upcoming"] = [task("Board call", { due: "2026-12-01" as PlainDate, due_time: "13:00", due_value: stored })];
    renderApp({ core });
    await ready();
    expect(await screen.findByText(/1:00\sPM/)).toBeInTheDocument();
    core.data.tasks["upcoming"] = [task("Board call", { due: "2026-12-01" as PlainDate, due_time: "07:00", due_value: stored })];
    act(() => {
      core.emit({ kind: "timeZoneChanged" });
    });
    expect(await screen.findByText(/7:00\sAM/)).toBeInTheDocument();
    expect(screen.queryByText(/1:00\sPM/)).toBeNull();
  });
});
