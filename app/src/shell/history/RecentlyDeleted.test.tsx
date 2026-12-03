// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.115: "Recently deleted" (docs/proposals/version-history.md step 4, §Q-a 5 (a)): the notes
// deleted within retention, newest first, with Restore, which opens the note (under its
// "(restored …)" name when the path is taken); reached from the Notes tab.
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { DeletedNote, NotePath, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { okResult, VAULT } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";
import { settle } from "../../test/settle";

const gone = (path: string, at: string, actor: string, title: string | null, change: string): DeletedNote => ({
  vault: VAULT.id,
  path: path as NotePath,
  title,
  deleted_at: at,
  actor: actor,
  change,
});

function demo(deleted: DeletedNote[]) {
  window.location.hash = "#/deleted";
  const core = createDemoCore({ conflicts: false });
  core.data.deleted = deleted;
  core.data.versionTexts = { "c-7": "# Old plan\n", "c-8": "# Shopping\n" };
  return core;
}

const TWO = [gone("Work/Old plan.md", "2026-11-24T08:00:00Z", "app", "Old plan", "c-7"), gone("Shopping.md", "2026-11-25T09:30:00Z", "agent:claude", null, "c-8")];

afterEach(() => {
  window.location.hash = "";
});

describe("R-3.6.115: Recently deleted", () => {
  it("lists the deleted notes newest first, with who, when and where", async () => {
    renderApp({ core: demo(TWO) });
    const page = await screen.findByRole("region", { name: en["deleted.title"] });
    const rows = await within(page).findAllByRole("listitem");
    expect(rows.map((r) => within(r).getAllByText(/./, { selector: ".list__title" })[0]?.textContent)).toEqual(["Shopping", "Old plan"]);
    expect(within(present(rows[0])).getByText(/^Deleted by claude \(agent\), /)).toBeInTheDocument();
    expect(within(present(rows[1])).getByText(/^Deleted by this app, /)).toBeInTheDocument();
    expect(within(present(rows[1])).getByText("Work/Old plan.md")).toBeInTheDocument();
    await settle();
  });

  it("restores a note and opens it", async () => {
    const { core } = renderApp({ core: demo(TWO) });
    await userEvent.click(await screen.findByRole("button", { name: "Restore “Old plan”" }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Work/Old%20plan.md");
    });
    expect(core.restoredVersions).toEqual(["Work/Old plan.md@c-7"]);
    expect(await screen.findByText("Restored “Old plan”.")).toBeInTheDocument();
    await settle();
  });

  it("opens a note restored under its restored name when its path is taken", async () => {
    const core = demo(TWO);
    const taken = "Shopping (restored 2026-12-01).md" as NotePath;
    core.restoreVersion = () => Promise.resolve(okResult({ created: taken, change: "c-9", changes: ["c-9"] }));
    renderApp({ core });
    // The keyboard reaches Restore and presses it.
    const restore = await screen.findByRole("button", { name: "Restore “Shopping”" });
    restore.focus();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(window.location.hash).toBe(`#/notes/${encodeURIComponent("Shopping (restored 2026-12-01).md")}`);
    });
    expect(await screen.findByText(`Restored “Shopping” as ${taken}, since its old name is taken.`)).toBeInTheDocument();
    await settle();
  });

  it("says when nothing was deleted recently", async () => {
    renderApp({ core: demo([]) });
    expect(await screen.findByText(en["deleted.emptyTitle"])).toBeInTheDocument();
    await settle();
  });

  it("is reached from the Notes tab", async () => {
    const core = demo(TWO);
    window.location.hash = "#/notes";
    renderApp({ core });
    const link = await screen.findByRole("link", { name: en["deleted.title"] });
    await userEvent.click(link);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/deleted");
    });
    expect(await screen.findByRole("region", { name: en["deleted.title"] })).toBeInTheDocument();
    expect(link).toHaveAttribute("aria-current", "page");
    await settle();
  });

  it("asks for one restore however often Restore is pressed while it runs", async () => {
    const core = demo(TWO);
    // The restore waits until let go, as a slow disk would make it.
    const restoreVersion = core.restoreVersion.bind(core);
    let release: () => void = () => undefined;
    let calls = 0;
    core.restoreVersion = (...args) => {
      calls += 1;
      return new Promise((resolve, reject) => {
        release = () => {
          restoreVersion(...args).then(resolve, reject);
        };
      });
    };
    renderApp({ core });
    const restore = await screen.findByRole("button", { name: "Restore “Old plan”" });
    await userEvent.click(restore);
    expect(restore).toBeDisabled();
    await userEvent.click(restore);
    expect(calls).toBe(1);
    act(() => {
      release();
    });
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Work/Old%20plan.md");
    });
    expect(core.restoredVersions).toEqual(["Work/Old plan.md@c-7"]);
    expect(screen.queryByText(en["error.conflict"])).toBeNull();
    await settle();
  });

  it("says why a restore failed, stays on the page and offers Restore again", async () => {
    const core = demo(TWO);
    core.failNext("restoreVersion", new CoreError("conflict", "changed since it was read"));
    renderApp({ core });
    const restore = await screen.findByRole("button", { name: "Restore “Old plan”" });
    await userEvent.click(restore);
    expect(await screen.findByText(en["error.conflict"])).toBeInTheDocument();
    expect(window.location.hash).toBe("#/deleted");
    expect(core.restoredVersions).toEqual([]);
    expect(restore).toBeEnabled();
    await settle();
  });

  it("with several vaults names each note's vault and opens a restored note in its own", async () => {
    const core = demo([]);
    const team = "v-team" as VaultId;
    core.data.vaults = [...core.data.vaults, { id: team, name: "Team", location: { kind: "folder", path: "/home/me/Team" }, week_start: "monday", statuses: [], history_days: 30 }];
    core.data.deleted = [{ ...gone("Shopping.md", "2026-11-25T09:30:00Z", "app", null, "c-8"), vault: team }];
    renderApp({ core });
    const page = await screen.findByRole("region", { name: en["deleted.title"] });
    expect(await within(page).findByText("Team: Shopping.md")).toBeInTheDocument();
    await userEvent.click(within(page).getByRole("button", { name: "Restore “Shopping”" }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Shopping.md?vault=v-team");
    });
    await settle();
  });
});
