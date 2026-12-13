// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.85: "Give this to an agent" — the agent, the Context section over the core's pack
// (R-3.10.34), the one `set_context` write, the ready prompt (R-3.3.91) and Claude Code's
// terminal line; "Edit context" and the detail panel's Context.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { afterEach, describe, expect, it, vi } from "vitest";
import { VaultClient } from "@vault-wasm/js/src/client";
import { MemoryStorage } from "@vault-wasm/js/src/storage";
import { MemoryWal } from "@vault-wasm/js/src/wal";
import type { CoreApi } from "../../core/api";
import { CoreProvider } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import { createWasmCore, type WasmModule, type WebVaultLike } from "../../core/wasm";
import { BROWSER_VAULT } from "../../core/webStorage";
import type { ContextEntry, NotePath, TaskId, TaskRef, TaskRow, VaultSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { coreWasm } from "../../test/coreParse";
import { createDemoCore, withAgents, withContextPack } from "../../test/demoData";
import { keyOf, okResult, refOf, VAULT, withName, type FakeCore } from "../../test/fakeCore";
import { appStateOf, createFakePlatform, present, renderApp } from "../../test/render";
import { AppStateProvider } from "../AppState";
import { ToastProvider } from "../Toast";
import { EditContextDialog, GiveDialog } from "./GiveDialog";
import { TaskContext, useAttachedTier } from "./TaskContext";

function wrap(core: CoreApi, children: ReactNode, vault: VaultSummary = VAULT) {
  return (
    <IntlProvider locale="en-US" messages={en}>
      <CoreProvider core={core}>
        <PlatformProvider platform={createFakePlatform("web")}>
          <ToastProvider>
            <AppStateProvider value={appStateOf(vault)}>{children}</AppStateProvider>
          </ToastProvider>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>
  );
}

function demo(): { core: FakeCore; row: TaskRow } {
  const core = createDemoCore();
  withAgents(core);
  withContextPack(core);
  return { core, row: present(core.data.tasks["today"]?.[0]) };
}

async function openGive(core: FakeCore, row: TaskRow, onClose: () => void = () => undefined, vault: VaultSummary = VAULT) {
  render(wrap(core, <GiveDialog row={row} onClose={onClose} />, vault));
  const dialog = await screen.findByRole("dialog", { name: "Give “Pick a CMS #web” to an agent" });
  await within(dialog).findByText(/ of yours · /u);
  return dialog;
}

const NOTE = "Keep the hosting we have; the agency prefers a headless CMS.";

/** The detail panel's Context section: the pack read as the panel reads it, and a mark once it has loaded. */
function Context({ row }: { readonly row: TaskRow }) {
  const pack = useAttachedTier(row);
  return (
    <>
      <TaskContext row={row} pack={pack} />
      {pack.status === "ready" && <span data-testid="pack-loaded" />}
    </>
  );
}
const context = (dialog: HTMLElement) => within(dialog).getByRole("region", { name: en["give.context"] });
const item = (dialog: HTMLElement, shown: string) => present(within(context(dialog)).getByText(shown).closest("li"));
/** Types `text` into the field as written (no key descriptors: `[` and `{` stay themselves), then Enter. */
async function enter(field: HTMLElement, text: string) {
  await userEvent.click(field);
  await userEvent.paste(text);
  await userEvent.keyboard("{Enter}");
}

describe("R-3.6.85: the Give dialog's Context section", () => {
  it("lists the person's text and links and the links found, each with its reason; a pin mark on attached ones and Remove on all but the task", async () => {
    // Decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links: no
    // meter, no sizes, no "Didn't fit" and no secret check; a count instead.
    const { core, row } = demo();
    const dialog = await openGive(core, row);
    expect(within(dialog).getByRole("heading", { name: en["give.agent"] })).toBeInTheDocument();
    expect(within(dialog).getByRole("heading", { name: en["give.context"] })).toBeInTheDocument();
    expect(within(dialog).getByText("2 of yours · 4 found")).toBeInTheDocument();
    expect(within(dialog).getByText(en["give.contextHint"])).toBeInTheDocument();
    const budget = item(dialog, "Budget 2027");
    // A link with the words after it on its bullet.
    expect(within(budget).getByText("the numbers we agreed on")).toBeInTheDocument();
    expect(within(budget).getByText(/^Attached in the app$/u)).toBeInTheDocument();
    expect(within(budget).getByRole("img", { name: en["give.pinned"] })).toBeInTheDocument();
    expect(within(budget).queryByRole("button", { name: /^Pin / })).toBeNull();
    expect(within(budget).getByRole("button", { name: "Remove Budget 2027 from the context" })).toBeInTheDocument();
    // The person's text, word for word.
    const note = item(dialog, NOTE);
    expect(within(note).getByRole("img", { name: en["give.pinned"] })).toBeInTheDocument();
    expect(within(note).getByRole("button", { name: `Remove ${NOTE} from the context` })).toBeInTheDocument();
    expect(within(item(dialog, "Landing page")).getByText(/^Linked from the task$/u)).toBeInTheDocument();
    expect(within(item(dialog, "Website relaunch")).getByText(/^The overview of Website relaunch$/u)).toBeInTheDocument();
    expect(within(item(dialog, "CMS comparison")).getByText(/^Mentions “CMS”$/u)).toBeInTheDocument();
    expect(within(item(dialog, "CMS comparison")).getByRole("button", { name: "Pin CMS comparison to the context" })).toBeInTheDocument();
    // The task itself is always there: no Remove.
    expect(within(item(dialog, "Pick a CMS")).getByText(/^The task itself/u)).toBeInTheDocument();
    expect(within(item(dialog, "Pick a CMS")).queryByRole("button", { name: /^Remove/u })).toBeNull();
    expect(within(dialog).queryByText(/characters/u)).toBeNull();
  });

  it("opens a read-only preview of the task as the agent gets it", async () => {
    const { core, row } = demo();
    const dialog = await openGive(core, row);
    const title = within(context(dialog)).getByRole("button", { name: "Pick a CMS" });
    expect(title).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(title);
    expect(title).toHaveAttribute("aria-expanded", "true");
    expect(within(dialog).getByRole("region", { name: "What the agent gets from Pick a CMS" })).toHaveTextContent(/Compare three options/u);
  });

  it("removes an item: the pack is asked again without it, and it can be put back", async () => {
    const { core, row } = demo();
    const dialog = await openGive(core, row);
    await userEvent.click(within(dialog).getByRole("button", { name: "Remove Landing page from the context" }));
    await within(dialog).findByText("2 of yours · 3 found");
    expect(core.contextAsked.at(-1)?.options).toEqual({ exclude: ["Landing page.md"] });
    expect(within(dialog).queryByRole("button", { name: "Remove Landing page from the context" })).toBeNull();
    const left = within(dialog).getByRole("region", { name: en["give.removed"] });
    await userEvent.click(within(left).getByRole("button", { name: "Put Landing page back" }));
    await within(dialog).findByText("2 of yours · 4 found");
    expect(core.contextAsked.at(-1)?.options).toEqual({ exclude: [] });
  });

  it("adds a note for the agent: listed as the person's, written as a bullet without a link (add_text)", async () => {
    const { core, row } = demo();
    const dialog = await openGive(core, row);
    const field = within(dialog).getByRole("textbox", { name: en["give.note"] });
    const add = within(dialog).getByRole("button", { name: en["give.noteAdd"] });
    expect(add).toBeDisabled();
    await userEvent.type(field, "  Use the 2027 numbers{Enter}");
    // Add asks the core how the text is written (review question app-ui#2), then empties the field.
    await waitFor(() => {
      expect(field).toHaveValue("");
    });
    await userEvent.type(field, "Ask before booking");
    await userEvent.click(add);
    expect(await within(dialog).findByText("4 of yours · 4 found")).toBeInTheDocument();
    const added = item(dialog, "Use the 2027 numbers");
    expect(within(added).getByText(en["give.reason.addedNow"])).toBeInTheDocument();
    await userEvent.click(within(item(dialog, "Ask before booking")).getByRole("button", { name: "Remove Ask before booking from the context" }));
    expect(within(context(dialog)).queryByText("Ask before booking")).toBeNull();
    // The person's note already on the list, taken off by its text.
    await userEvent.click(within(item(dialog, NOTE)).getByRole("button", { name: `Remove ${NOTE} from the context` }));
    // A text bullet is never sent as `exclude` (review finding app-ui#1): its `path:line` name
    // could name a task below it once Give has taken the bullet off.
    expect(core.contextAsked.at(-1)?.options).toEqual({ exclude: [] });
    await userEvent.click(within(dialog).getByRole("radio", { name: /^codex/u }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.give"] }));
    await within(dialog).findByText(/^Given to codex\./u);
    expect(core.applied[0]?.ops[0]).toMatchObject({ kind: "set_context", add: [], add_text: ["Use the 2027 numbers"], remove: [NOTE] });
    const block = within(dialog).getByText(en["give.prompt"]).closest(".connect__block");
    expect(block).toHaveTextContent("First call `get_task_context` for");
    expect(block).not.toHaveTextContent("with `exclude`");
    expect(block).not.toHaveTextContent("--exclude");
  });

  // Review question app-ui#2 (assumed 2026-11-30, not confirmed): Add asks the core how the text
  // would be written; a text it would refuse, or that would write nothing, is not listed, and the
  // field says why; a list marker it takes off is not listed.
  it.each([
    ["[[Website brief]] has the numbers", en["give.noteRefused.link"].replace("{attach}", en["give.attach"])],
    ["[ ] book the venue", en["give.noteRefused.markdown"]],
    ["> the agency said so", en["give.noteRefused.markdown"]],
    ["# Plan", en["give.noteRefused.markdown"]],
    ["-", en["give.noteRefused.empty"]],
  ])("does not list %j and says why under the field", async (text, why) => {
    const { core, row } = demo();
    const dialog = await openGive(core, row);
    const field = within(dialog).getByRole("textbox", { name: en["give.note"] });
    await enter(field, text);
    const said = await within(dialog).findByText(why);
    // Announced as it arrives: focus stays in the field, so aria-describedby alone says nothing.
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(why);
    expect(field).toHaveValue(text);
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(field).toHaveAccessibleDescription(why);
    expect(within(dialog).getByText("2 of yours · 4 found")).toBeInTheDocument();
    // A changed text is a new question: the reason goes until Add asks again.
    await userEvent.type(field, " x");
    expect(said).not.toBeInTheDocument();
    expect(field).not.toHaveAttribute("aria-invalid", "true");
    await userEvent.click(within(dialog).getByRole("radio", { name: /^codex/u }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.give"] }));
    await within(dialog).findByText(/^Given to codex\./u);
    expect(core.applied[0]?.ops[0]).toMatchObject({ kind: "set_context", add_text: [] });
  });

  it("lists a note as the core writes it, its list marker taken off, once", async () => {
    const { core, row } = demo();
    const dialog = await openGive(core, row);
    const field = within(dialog).getByRole("textbox", { name: en["give.note"] });
    await enter(field, "- See [[Website brief]] first");
    await waitFor(() => {
      expect(field).toHaveValue("");
    });
    expect(field).not.toHaveAttribute("aria-invalid", "true");
    await enter(field, "See [[Website brief]] first");
    await waitFor(() => {
      expect(field).toHaveValue("");
    });
    expect(within(context(dialog)).getAllByText("See [[Website brief]] first")).toHaveLength(1);
    expect(within(dialog).getByText("3 of yours · 4 found")).toBeInTheDocument();
  });

  it("says what went wrong when the core can't check the note", async () => {
    const { core, row } = demo();
    const dialog = await openGive(core, row);
    core.failNext("contextText", new CoreError("internal"));
    const field = within(dialog).getByRole("textbox", { name: en["give.note"] });
    await userEvent.type(field, "Ask Sam{Enter}");
    expect(await within(dialog).findByText(en["error.internal"])).toBeInTheDocument();
    expect(field).toHaveValue("Ask Sam");
    expect(within(dialog).getByText("2 of yours · 4 found")).toBeInTheDocument();
  });

  it("gives: one set_context with the agent and the list's changes (pinned, attached by search; removed), then the prompt", async () => {
    const { core, row } = demo();
    const dialog = await openGive(core, row);
    const give = within(dialog).getByRole("button", { name: en["give.give"] });
    // Two agents known: none is chosen for the person.
    expect(give).toBeDisabled();
    await userEvent.click(within(dialog).getByRole("button", { name: "Pin CMS comparison to the context" }));
    expect(within(item(dialog, "CMS comparison")).getByRole("img", { name: en["give.pinned"] })).toBeInTheDocument();
    expect(within(dialog).getByText("3 of yours · 3 found")).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: "Remove Landing page from the context" }));
    await within(dialog).findByText("3 of yours · 2 found");
    // Attach a note or task…: the link suggestions over the task's vault.
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.attach"] }));
    await userEvent.type(within(dialog).getByRole("combobox", { name: en["give.attachSearch"] }), "Tasks");
    await userEvent.click(await within(dialog).findByRole("option", { name: /Website relaunch › Tasks/u }));
    expect(within(context(dialog)).getByText("Website relaunch › Tasks")).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("radio", { name: /^Claude/u }));
    await userEvent.click(give);
    await within(dialog).findByText(/^Given to Claude\./u);
    expect(core.applied).toHaveLength(1);
    expect(core.applied[0]?.ops).toEqual([
      {
        kind: "set_context",
        task: { vault: row.vault, path: row.path, line: row.line, id: row.id },
        // The attached items are not sent: what the list has stays unless removed.
        add: ["[[Work/CMS comparison]]", "[[Website relaunch#Tasks]]"],
        add_text: [],
        remove: ["[[Landing page]]"],
        assign: "agent:claude",
      },
    ]);
    // The ready prompt names the removed item as exclude and says the agent opens the links;
    // Claude Code also gets its terminal line.
    const prompt = `In my Allmend vault, work on the task ${String(row.id)}: "Pick a CMS #web". First call \`get_task_context\` for ${String(row.id)}, with \`exclude\` ["Landing page.md"] and read what it gives you`;
    const blocks = within(dialog).getAllByRole("button", { name: en["connect.copy"] });
    expect(blocks).toHaveLength(2);
    const block = within(dialog).getByText(en["give.prompt"]).closest(".connect__block");
    expect(block).toHaveTextContent(prompt);
    expect(block).toHaveTextContent("open the ones you need with `read_note` or `get_task`; the context is a starting point, not a limit.");
    // Without MCP the CLI leaves out the same item (review question app-ui-core#2).
    expect(block).toHaveTextContent(`(without MCP, run \`allmend context ${String(row.id)} --exclude 'Landing page.md'\`)`);
    expect(within(dialog).getByText(en["give.terminal"]).closest(".connect__block")).toHaveTextContent(`cd "/home/me/Personal" && claude "In my Allmend vault, work on the task ${String(row.id)}: \\"Pick a CMS #web\\".`);
    expect(within(dialog).getByRole("link", { name: en["give.openSettings"] })).toHaveAttribute("href", "#/settings");
  });

  it("lists an attached item once when a re-read of the pack finds it too (review finding app-ui#5)", async () => {
    const { core, row } = demo();
    core.data.search = [{ kind: "notes", vault: VAULT.id, path: "Old plan.md" as NotePath, label: "Old plan", insert: "Old plan" }];
    const dialog = await openGive(core, row);
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.attach"] }));
    await userEvent.type(within(dialog).getByRole("combobox", { name: en["give.attachSearch"] }), "Old");
    await userEvent.click(await within(dialog).findByRole("option", { name: /Old plan/u }));
    const key = present(Object.keys(core.data.contexts)[0]);
    const pack = present(core.data.contexts[key]);
    const old = withName({ kind: "note", path: "Old plan.md" as NotePath, line: null, id: null, heading: null, title: "Old plan", reason: { kind: "matches", words: ["plan"] }, tier: "related", text: "" } as const);
    core.data.contexts[key] = { ...pack, items: [...pack.items, old] };
    await userEvent.click(within(dialog).getByRole("button", { name: "Remove Landing page from the context" }));
    await within(dialog).findByText("3 of yours · 3 found");
    expect(within(context(dialog)).getAllByText("Old plan")).toHaveLength(1);
  });

  it("pins a picked note the pack already proposes, found by its path, and lists it once (review finding app-ui#2)", async () => {
    // The suggestion inserts a note by its title, the list writes it by its path: matched by link
    // text, a note in a folder was attached a second time instead of pinned.
    const { core, row } = demo();
    core.data.search = [
      { kind: "notes", vault: VAULT.id, path: "Work/CMS comparison.md" as NotePath, label: "CMS comparison", insert: "CMS comparison" },
      { kind: "notes", vault: VAULT.id, path: "Meeting notes.md" as NotePath, label: "Meeting notes", insert: "Meeting notes" },
    ];
    const dialog = await openGive(core, row);
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.attach"] }));
    const field = within(dialog).getByRole("combobox", { name: en["give.attachSearch"] });
    await userEvent.type(field, "CMS");
    await userEvent.click(await within(dialog).findByRole("option", { name: /CMS comparison/u }));
    expect(within(context(dialog)).getAllByText("CMS comparison")).toHaveLength(1);
    expect(within(item(dialog, "CMS comparison")).getByRole("img", { name: en["give.pinned"] })).toBeInTheDocument();
    await userEvent.type(field, "Meeting");
    await userEvent.click(await within(dialog).findByRole("option", { name: /Meeting notes/u }));
    expect(within(context(dialog)).getAllByText("Meeting notes")).toHaveLength(1);
    expect(within(context(dialog)).queryByText(en["give.reason.addedNow"])).toBeNull();
    await userEvent.click(within(dialog).getByRole("radio", { name: /^Claude/u }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.give"] }));
    await within(dialog).findByText(/^Given to Claude\./u);
    expect(core.applied[0]?.ops[0]).toMatchObject({ kind: "set_context", add: ["[[Work/CMS comparison]]", "[[Meeting notes]]"], remove: [] });
  });

  describe("attaching a task without an @id (R-3.6.21)", () => {
    /** The demo, a search for `label` that finds an id-less task at `line` of the task's note, and the id `ensure_id` gives it. */
    function idlessTask(label: string, line: (row: TaskRow) => number) {
      const { core, row } = demo();
      const at = { vault: row.vault, path: row.path, line: line(row), id: null };
      core.data.search = [{ kind: "tasks", vault: row.vault, path: row.path, label, insert: "", task: at }];
      core.result = (ops) => (ops[0]?.kind === "ensure_id" ? okResult({ task: { ...at, id: "t-new1" as TaskId } }) : okResult());
      return { core, row, at };
    }

    async function attach(dialog: HTMLElement, typed: string, option: RegExp) {
      await userEvent.click(within(dialog).getByRole("button", { name: en["give.attach"] }));
      await userEvent.type(within(dialog).getByRole("combobox", { name: en["give.attachSearch"] }), typed);
      await userEvent.click(await within(dialog).findByRole("option", { name: option }));
    }

    it("gives it an id first and attaches it by that id", async () => {
      const { core, row, at } = idlessTask("Call the printer", (r) => r.line + 9);
      const dialog = await openGive(core, row);
      await attach(dialog, "printer", /Call the printer/u);
      expect(await within(context(dialog)).findByText("Call the printer")).toBeInTheDocument();
      expect(core.applied.map((a) => a.ops)).toEqual([[{ kind: "ensure_id", task: at }]]);
      await userEvent.click(within(dialog).getByRole("radio", { name: /^Claude/u }));
      await userEvent.click(within(dialog).getByRole("button", { name: en["give.give"] }));
      await within(dialog).findByText(/^Given to Claude\./u);
      expect(core.applied[1]?.ops[0]).toMatchObject({ kind: "set_context", add: ["[[@t-new1]]"] });
    });

    it("pins one the pack lists already, found by where it is, and lists it once", async () => {
      // Regression: matched by its new id only, which the pack's item doesn't have, the task
      // was added a second time.
      const { core, row } = idlessTask("Ask Sam which CMS the agency knows", (r) => r.line + 5);
      const key = keyOf(refOf(row));
      const pack = present(core.data.contexts[key]);
      const ask = withName({ kind: "task", path: row.path, line: row.line + 5, id: null, heading: null, title: "Ask Sam which CMS the agency knows", reason: { kind: "linked" }, tier: "linked", text: "" } as const);
      core.data.contexts[key] = { ...pack, items: [...pack.items, ask] };
      const dialog = await openGive(core, row);
      await attach(dialog, "Ask Sam", /Ask Sam which CMS/u);
      await waitFor(() => {
        expect(within(item(dialog, "Ask Sam which CMS the agency knows")).getByRole("img", { name: en["give.pinned"] })).toBeInTheDocument();
      });
      expect(within(context(dialog)).getAllByText("Ask Sam which CMS the agency knows")).toHaveLength(1);
      expect(within(context(dialog)).queryByText(en["give.reason.addedNow"])).toBeNull();
    });

    it("adds nothing when the task picked is the one being given", async () => {
      const { core, row } = idlessTask("Pick a CMS", (r) => r.line);
      const dialog = await openGive(core, row);
      await attach(dialog, "Pick a CMS", /Pick a CMS/u);
      await waitFor(() => {
        expect(core.applied).toHaveLength(1);
      });
      expect(within(context(dialog)).queryByText(en["give.reason.addedNow"])).toBeNull();
    });

    it("offers two such tasks of one note as two options (review finding app-ui#2)", async () => {
      // Regression: both had the key `tasks:<path>:`, and React warned of the duplicate.
      const { core, row, at } = idlessTask("Call the printer", (r) => r.line + 9);
      core.data.search = [
        { kind: "tasks", vault: row.vault, path: row.path, label: "Call the printer", insert: "", task: at },
        { kind: "tasks", vault: row.vault, path: row.path, label: "Call the printer again", insert: "", task: { ...at, line: at.line + 1 } },
      ];
      const errors = vi.spyOn(console, "error").mockImplementation(() => undefined);
      try {
        const dialog = await openGive(core, row);
        await userEvent.click(within(dialog).getByRole("button", { name: en["give.attach"] }));
        await userEvent.type(within(dialog).getByRole("combobox", { name: en["give.attachSearch"] }), "printer");
        await waitFor(() => {
          expect(within(dialog).getAllByRole("option")).toHaveLength(2);
        });
        expect(errors.mock.calls.filter((c) => String(c[0]).includes("same key"))).toEqual([]);
      } finally {
        errors.mockRestore();
      }
    });

    it("says why when it can't be given an id, and attaches nothing", async () => {
      const { core, row } = idlessTask("Call the printer", (r) => r.line + 9);
      core.failNext("applyOps", new CoreError("conflict"));
      const dialog = await openGive(core, row);
      await attach(dialog, "printer", /Call the printer/u);
      expect(await screen.findByText(en["error.conflict"])).toBeInTheDocument();
      expect(within(context(dialog)).queryByText(en["give.reason.addedNow"])).toBeNull();
    });
  });

  it("picks a suggestion from the keyboard, closes the suggestions on Escape, and unpins", async () => {
    const { core, row } = demo();
    const dialog = await openGive(core, row);
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.attach"] }));
    const field = within(dialog).getByRole("combobox", { name: en["give.attachSearch"] });
    await waitFor(() => {
      expect(field).toHaveFocus();
    });
    await userEvent.type(field, "Landing");
    await within(dialog).findByRole("option", { name: /Landing page/u });
    await userEvent.keyboard("{Escape}");
    expect(within(dialog).queryByRole("option")).toBeNull();
    // Escape closed the suggestions only: the dialog stays.
    expect(dialog).toBeInTheDocument();
    await userEvent.type(field, "{Backspace}g");
    await within(dialog).findByRole("option", { name: /Landing page/u });
    await userEvent.keyboard("{ArrowDown}{ArrowUp}{Enter}");
    // Proposed already: picking it pins it, once.
    expect(within(item(dialog, "Landing page")).getByRole("img", { name: en["give.pinned"] })).toBeInTheDocument();
    expect(within(context(dialog)).queryByText(en["give.reason.addedNow"])).toBeNull();
    await userEvent.type(field, "zzz");
    expect(await within(dialog).findByText(en["give.attachNone"])).toBeInTheDocument();
    await userEvent.clear(field);
    await userEvent.type(field, "Tasks");
    await within(dialog).findByRole("option", { name: /Website relaunch › Tasks/u });
    await userEvent.keyboard("{ArrowDown}{Enter}");
    const added = present(within(context(dialog)).getByText(en["give.reason.addedNow"]).closest("li"));
    await userEvent.click(within(added).getByRole("button", { name: /^Remove .* from the context$/u }));
    expect(within(context(dialog)).queryByText(en["give.reason.addedNow"])).toBeNull();
    const pin = within(dialog).getByRole("button", { name: "Pin CMS comparison to the context" });
    await userEvent.click(pin);
    expect(pin).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(within(dialog).getByRole("button", { name: "Unpin CMS comparison" }));
    expect(within(item(dialog, "CMS comparison")).queryByRole("img", { name: en["give.pinned"] })).toBeNull();
  });

  it("names a removed task without an @id by its line after the write moved it down", async () => {
    // Review question vault-core-session#7: such a task is named `path:line`, so removing it
    // leaves out that one task; Give's list pushes the tasks below the task down, so the prompt
    // names it where it is after the write.
    const { core, row } = demo();
    const key = keyOf(refOf(row));
    const pack = present(core.data.contexts[key]);
    const sibling = (line: number): ContextEntry => withName({
      kind: "task",
      path: row.path,
      line,
      id: null,
      heading: null,
      title: "Check catering",
      reason: { kind: "sibling" },
      tier: "neighbours",
      text: "",
    });
    core.data.contexts[key] = { ...pack, items: [...pack.items, sibling(row.line + 2)] };
    const applyOps = core.applyOps.bind(core);
    core.applyOps = async (vault, ops) => {
      const result = await applyOps(vault, ops);
      // The two lines of the new list are above the sibling now.
      core.data.contexts[key] = { ...pack, items: [...pack.items, sibling(row.line + 4)] };
      return result;
    };
    const dialog = await openGive(core, row);
    await userEvent.click(within(dialog).getByRole("button", { name: "Remove Check catering from the context" }));
    await waitFor(() => {
      expect(core.contextAsked.at(-1)?.options.exclude).toEqual([`${row.path}:${String(row.line + 2)}`]);
    });
    await userEvent.click(within(dialog).getByRole("radio", { name: /^codex/u }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.give"] }));
    await within(dialog).findByText(/^Given to codex\./u);
    const moved = `${row.path}:${String(row.line + 4)}`;
    const block = present(within(dialog).getByText(en["give.prompt"]).closest(".connect__block"));
    expect(block).toHaveTextContent(`with \`exclude\` ["${moved}"]`);
    expect(block).toHaveTextContent(`--exclude '${moved}'`);
  });

  it("starts Claude Code in PowerShell for a Windows vault folder, the prompt pasted, not put on the line", async () => {
    // Review questions app-ui#3, delta1#2 (assumed 2026-11-30): Windows PowerShell 5.1 has no
    // `&&` and claude.cmd would let cmd.exe run a `&` in a title, so no prompt on the line.
    const { core, row } = demo();
    const windows: VaultSummary = { ...VAULT, location: { kind: "folder", path: "C:\\Users\\me\\Bob's Vault" } };
    const dialog = await openGive(core, row, () => undefined, windows);
    await userEvent.click(within(dialog).getByRole("radio", { name: /^Claude/u }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.give"] }));
    await within(dialog).findByText(/^Given to Claude\./u);
    expect(within(dialog).queryByText(en["give.terminal"])).toBeNull();
    const block = present(within(dialog).getByText(en["give.terminalPaste"]).closest(".connect__block"));
    expect(present(block.querySelector("code, pre")).textContent).toBe("Set-Location -LiteralPath 'C:\\Users\\me\\Bob''s Vault'; claude");
  });

  it("shows only the prompt for an agent that isn't Claude Code", async () => {
    const { core, row } = demo();
    const dialog = await openGive(core, row);
    await userEvent.click(within(dialog).getByRole("radio", { name: /^codex/u }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.give"] }));
    await within(dialog).findByText(/^Given to codex\./u);
    expect(core.applied[0]?.ops[0]).toMatchObject({ kind: "set_context", add: [], add_text: [], remove: [], assign: "agent:codex" });
    expect(within(dialog).getAllByRole("button", { name: en["connect.copy"] })).toHaveLength(1);
    expect(within(dialog).queryByText(en["give.terminal"])).toBeNull();
  });

  it("closes on Escape, writing nothing, with focus inside while open", async () => {
    const { core, row } = demo();
    const onClose = vi.fn();
    const dialog = await openGive(core, row, onClose);
    expect(dialog.contains(document.activeElement)).toBe(true);
    await userEvent.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledOnce();
    expect(core.applied).toEqual([]);
  });

  it("offers Connect an agent… beside the known agents, and says when the vault has none", async () => {
    const { core, row } = demo();
    core.data.agents = [];
    render(wrap(core, <GiveDialog row={row} onClose={() => undefined} />));
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByText(en["give.agentNone"])).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: en["give.connect"] })).toBeInTheDocument();
  });
});

describe("R-3.6.85: where Give this to an agent is offered", () => {
  it("is in an open task's … menu and opens the dialog", async () => {
    window.location.hash = "#/today";
    const { core } = demo();
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: "More for “Pick a CMS #web”" }));
    await userEvent.click(within(screen.getByRole("menu")).getByRole("menuitem", { name: en["give.action"] }));
    const dialog = await screen.findByRole("dialog", { name: "Give “Pick a CMS #web” to an agent" });
    expect(await within(dialog).findByText("2 of yours · 4 found")).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("is not offered on a done or cancelled task, in the … menu or the detail panel (review finding app-ui-tasks#2)", async () => {
    window.location.hash = "#/upcoming";
    const { core } = demo();
    renderApp({ core });
    const status = await screen.findByRole("radiogroup", { name: en["tasks.status.label"] });
    await userEvent.click(within(status).getByRole("radio", { name: en["tasks.status.done"] }));
    for (const title of ["Send the newsletter", "Order business cards"]) {
      await userEvent.click(await screen.findByRole("button", { name: `More for “${title}”` }));
      const menu = screen.getByRole("menu");
      expect(within(menu).getAllByRole("menuitem").length).toBeGreaterThan(0);
      expect(within(menu).queryByRole("menuitem", { name: en["give.action"] })).toBeNull();
      await userEvent.keyboard("{Escape}");
    }
    for (const closed of [{ status: "done" as const }, { status: "cancelled" as const }]) {
      const row = { ...present(core.data.tasks["today"]?.[0]), ...closed };
      const view = render(wrap(core, <Context row={row} />));
      const section = await screen.findByRole("region", { name: en["give.context"] });
      expect(within(section).getByRole("button", { name: en["give.editContext"] })).toBeInTheDocument();
      expect(within(section).queryByRole("button", { name: en["give.action"] })).toBeNull();
      view.unmount();
    }
  });
});

describe("R-3.6.85: giving from the detail panel", () => {
  it("keeps the ready prompt when the write gives the task its @id (review finding app-ui-tasks#1)", async () => {
    window.location.hash = "#/today";
    const { core, row } = demo();
    // The task has no @id yet: the panel matches it by its title; set_context gives it one.
    const withId = (id: TaskId | null) => {
      const change = (r: TaskRow) => (r.path === row.path && r.line === row.line ? { ...r, id } : r);
      for (const key of Object.keys(core.data.tasks)) core.data.tasks[key] = (core.data.tasks[key] ?? []).map(change);
      const detail = present(core.data.details[keyOf(refOf(row))]);
      core.data.details[keyOf(refOf(row))] = { ...detail, task: change(detail.task) };
    };
    withId(null);
    core.result = (ops) => {
      if (ops.some((op) => op.kind === "set_context")) withId("t-new1" as TaskId);
      return okResult({ task: { ...row, id: "t-new1" as TaskId } });
    };
    const asked: TaskRef[] = [];
    const getTask = core.getTask.bind(core);
    core.getTask = (ref) => {
      asked.push(ref);
      return getTask(ref);
    };
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: "Details of “Pick a CMS #web”" }));
    const panel = await screen.findByRole("complementary", { name: "Pick a CMS #web" });
    await userEvent.click(await within(panel).findByRole("button", { name: en["give.action"] }));
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveAccessibleName("Give “Pick a CMS #web” to an agent");
    await within(dialog).findByText("2 of yours · 4 found");
    await userEvent.click(within(dialog).getByRole("radio", { name: /^Claude/u }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.give"] }));
    await within(dialog).findByText(/^Given to Claude\./u);
    // The panel loads the task again under its new id; the dialog and its prompt stay.
    await waitFor(() => {
      expect(asked.filter((ref) => ref.id === "t-new1")).not.toHaveLength(0);
    });
    await new Promise((resolve) => setTimeout(resolve, 50));
    const still = screen.getByRole("dialog", { name: "Give “Pick a CMS #web” to an agent" });
    expect(within(still).getByText(/^Given to Claude\./u)).toBeInTheDocument();
    expect(within(still).getByText(en["give.prompt"]).closest(".connect__block")).toHaveTextContent("work on the task t-new1");
  });
});

describe("R-3.6.85: Edit context and the detail panel's Context", () => {
  it("saves the list without assigning anyone, and writes nothing when nothing changed", async () => {
    const { core, row } = demo();
    const onClose = vi.fn();
    const view = render(wrap(core, <EditContextDialog row={row} onClose={onClose} />));
    const dialog = await screen.findByRole("dialog", { name: "Context for “Pick a CMS #web”" });
    await within(dialog).findByText("2 of yours · 4 found");
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.save"] }));
    expect(onClose).toHaveBeenCalledOnce();
    expect(core.applied).toEqual([]);
    view.unmount();
    render(wrap(core, <EditContextDialog row={row} onClose={onClose} />));
    const again = await screen.findByRole("dialog");
    await within(again).findByText("2 of yours · 4 found");
    await userEvent.click(within(again).getByRole("button", { name: "Remove Budget 2027 from the context" }));
    await within(again).findByText("1 of yours · 4 found");
    await userEvent.click(within(again).getByRole("button", { name: en["give.save"] }));
    await waitFor(() => {
      expect(core.applied).toHaveLength(1);
    });
    expect(core.applied[0]?.ops).toEqual([{ kind: "set_context", task: { vault: row.vault, path: row.path, line: row.line, id: row.id }, add: [], add_text: [], remove: ["[[Budget 2027]]"] }]);
  });

  it("shows the task's attached items under Context, its notes as written, with Edit context and Give this to an agent", async () => {
    // Decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list: a note
    // attached as a whole is one of the task's attached cards, not repeated here.
    const { core, row } = demo();
    render(wrap(core, <Context row={row} />));
    const section = await screen.findByRole("region", { name: en["give.context"] });
    expect(await within(section).findByText(NOTE)).toBeInTheDocument();
    expect(within(section).queryByText("Budget 2027")).toBeNull();
    // Only what is attached: the panel asks for that tier alone.
    expect(within(section).queryByText("Landing page")).toBeNull();
    expect(core.contextAsked.at(-1)?.options).toEqual({ include: ["attached"] });
    await userEvent.click(within(section).getByRole("button", { name: en["give.editContext"] }));
    const dialog = await screen.findByRole("dialog", { name: "Context for “Pick a CMS #web”" });
    // The Context section alone: no agent to pick.
    expect(within(dialog).queryByRole("heading", { name: en["give.agent"] })).toBeNull();
    await userEvent.keyboard("{Escape}");
    await userEvent.click(within(section).getByRole("button", { name: en["give.action"] }));
    expect(await screen.findByRole("dialog", { name: "Give “Pick a CMS #web” to an agent" })).toBeInTheDocument();
  });

  it("shows no list when nothing but notes and files is attached", async () => {
    // Decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list: those are
    // the attached cards; with nothing else the section offers Edit context alone (app-ui#3).
    const section = await contextOfFourth(() => [attachedEntry({ title: "Budget 2027" }), attachedEntry({ kind: "file", path: "attachments/plan.pdf" as NotePath, title: "plan.pdf" })]);
    expect(within(section).getByRole("button", { name: en["give.editContext"] })).toBeInTheDocument();
    expect(within(section).queryByRole("list")).toBeNull();
  });

  it("lists a heading of a note and a text, not a whole note or a file", async () => {
    // Decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list: a heading of
    // a note stays in the section; the whole note and the file are attached cards (app-ui#3).
    const section = await contextOfFourth((other) => [
      attachedEntry({ title: "Budget 2027" }),
      attachedEntry({ title: "Plan", path: "Plan.md" as NotePath, heading: "Q3", line: 4 }),
      attachedEntry({ kind: "file", path: "attachments/plan.pdf" as NotePath, title: "plan.pdf" }),
      attachedEntry({ kind: "text", path: other.path, line: other.line + 2, title: "Ask before booking", text: "Ask before booking" }),
    ]);
    const items = within(within(section).getByRole("list")).getAllByRole("listitem");
    expect(items.map((li) => li.textContent)).toEqual(["Plan", "Ask before booking"]);
  });
});

/** The Context section of the demo's fourth Today task, its `Context:` list `items`, once the pack has loaded. */
async function contextOfFourth(items: (row: TaskRow) => ContextEntry[]): Promise<HTMLElement> {
  const { core } = demo();
  const other = present(core.data.tasks["today"]?.[3]);
  core.data.contexts[keyOf(refOf(other))] = { task: { id: other.id, path: other.path, line: other.line, title: other.title }, items: items(other) };
  render(wrap(core, <Context row={other} />));
  const section = await screen.findByRole("region", { name: en["give.context"] });
  await screen.findByTestId("pack-loaded");
  return section;
}

/** An item of a task's `Context:` list as the pack gives it: a whole note unless told otherwise. */
function attachedEntry(extra: Partial<ContextEntry>): ContextEntry {
  const title = extra.title ?? "Budget 2027";
  return withName({ kind: "note", path: `${title}.md` as NotePath, line: null, id: null, heading: null, title, reason: { kind: "attached", by: "app" }, tier: "attached", text: "", ...extra });
}

describe("R-3.3.91, R-3.6.85: the ready prompt in every language", () => {
  const dir = join(import.meta.dirname, "../../i18n/locales");
  const catalogues = readdirSync(dir).filter((f) => f.endsWith(".json"));
  const ticked = (text: string) => text.split("`").filter((_, i) => i % 2 === 1);

  it("is in English what vault-core's work_on_task_prompt writes", () => {
    const guide = readFileSync(join(import.meta.dirname, "../../../../crates/vault-core/src/vault/guide.rs"), "utf8");
    const body = present(/pub fn work_on_task_prompt[\s\S]*?format!\(\s*"((?:[^"\\]|\\.)*)"\s*\)\s*\}/u.exec(guide)?.[1]).replace(/\\"/gu, '"');
    expect(/format!\(", with `exclude` \[\{\}\]", quoted_list\(exclude\)\)/u.exec(guide)).not.toBeNull();
    expect(en["give.readyPrompt"]).toBe(body.replace("{leave_out}", "{exclude}"));
    expect(en["give.readyPromptExclude"]).toBe(", with `exclude` [{list}]");
  });

  it.each(catalogues)("%s names exactly the tools and command the English one does, untranslated", (file) => {
    const catalogue = JSON.parse(readFileSync(join(dir, file), "utf8")) as Record<string, string>;
    expect(ticked(present(catalogue["give.readyPrompt"]))).toEqual(ticked(en["give.readyPrompt"]));
    expect(ticked(present(catalogue["give.readyPromptExclude"]))).toEqual(["exclude"]);
    // The CLI fallback is the app's, never translated: one placeholder in backticks.
    expect(ticked(present(catalogue["give.readyPrompt"]))).toContain("{cli}");
    expect(present(catalogue["give.readyPrompt"])).not.toContain("{allow}");
  });
});

// The real core (R-3.6.85): "Give this to an agent" and "Edit context" over vault-core's
// WASM build (the web core, crates/vault-wasm) and a vault in memory, so what reaches the file is
// what the core writes. Regression (decision 2026-11-30-give-and-edit-context-send-what-to-add-
// and-remove): the dialog wrote the whole `Context:` list from the pack's items, so the bullets the
// pack never shows (one without a link, a link that resolves to nothing) were deleted.
afterEach(() => {
  window.localStorage.clear();
});

// A Uint8Array of this realm: vault-wasm reads one from jsdom's TextEncoder as no file.
const encode = (text: string) => Uint8Array.from(Buffer.from(text, "utf8"));
const decode = (bytes: Uint8Array | null) => (bytes === null ? null : new TextDecoder().decode(bytes));

/** The note under test: a bullet without a link (with a `*` marker and trailing spaces), a link to no note, and two that resolve. */
const INBOX = [
  "# Inbox",
  "- [ ] Pick a CMS",
  "  Context:",
  "    * ask Sam first  ",
  "    - [[Gone note]] — was the plan",
  "    - [[Budget]] — the numbers",
  "    - [[Brief]]",
  "- [ ] Summarise the week @assign(agent:claude)",
  "",
].join("\n");

/** The real web core over a vault in memory holding `files`; the storage, to read what was written. */
async function realCore(files: Record<string, string>): Promise<{ core: CoreApi; storage: MemoryStorage; vault: VaultSummary }> {
  const storage = new MemoryStorage();
  const glue = coreWasm();
  // A new vault first (it writes its own starter notes), then the notes under test over them.
  const made = (await glue.openVault(BROWSER_VAULT, storage, { init: { name: "Vault", timezone: "UTC" } })) as WebVaultLike;
  await made.flush();
  for (const [path, text] of Object.entries(files)) await storage.write(path, encode(text));
  const module: WasmModule = {
    openVault: (id, store, options) => glue.openVault(id, store as never, options) as Promise<WebVaultLike>,
    openOpfs: () => Promise.resolve(storage),
    folderId: () => Promise.resolve("memory"),
    createClient: (vault) => new VaultClient(vault as never, new MemoryWal()),
    merge: {
      taskResults: (vaults, texts) => glue.mergeTaskResults([...vaults], [...texts]) as unknown,
      assignees: (lists) => glue.mergeAssignees(lists) as string[],
      history: (lists, limit) => glue.mergeHistory(lists, limit) as unknown[],
      searchResults: (results, limit) => glue.mergeSearchResults(results, limit) as unknown,
    },
    parseNote: (path, text) => glue.parseNote(path, text) as unknown,
    procedureCheck: (path, text) => glue.procedureCheck(path, text) as unknown,
    editProcedure: (text, line, op) => glue.editProcedure(text, line, op) as unknown,
    editTable: (text, tableLine, op) => glue.editTable(text, tableLine, op) as unknown,
    newTable: (columns, rows) => glue.newTable(columns, rows),
    captureDateOrder: (locale) => glue.captureDateOrder(locale) as unknown,
    contextText: (text) => glue.contextText(text) as unknown,
  };
  const core = createWasmCore(() => Promise.resolve(module));
  const vault = await core.openVault(BROWSER_VAULT);
  return { core, storage, vault };
}

async function taskRow(core: CoreApi, vault: VaultSummary): Promise<TaskRow> {
  return (await core.getTask({ vault: vault.id, path: "Inbox.md" as never, line: 2, id: null })).task;
}

const NOTES = { "Inbox.md": INBOX, "Budget.md": "# Budget\nVenues up to 2,000.\n", "Brief.md": "# Brief\nThree venues.\n" };

/** The Give dialog for "Pick a CMS" over the real core and NOTES. */
async function giveOverRealCore() {
  const { core, storage, vault } = await realCore(NOTES);
  const row = await taskRow(core, vault);
  render(wrap(core, <GiveDialog row={row} onClose={() => undefined} />, vault));
  const dialog = await screen.findByRole("dialog", { name: "Give “Pick a CMS” to an agent" });
  return { core, storage, vault, dialog };
}

describe("R-3.6.85 over the real core: the list keeps what the dialog never showed", () => {
  it("Give keeps an unlinked bullet and a link to no note byte for byte, taking off only what was removed", async () => {
    const { storage, dialog } = await giveOverRealCore();
    await userEvent.click(await within(dialog).findByRole("button", { name: "Remove Brief from the context" }));
    await within(dialog).findByRole("button", { name: "Put Brief back" });
    const give = within(dialog).getByRole("button", { name: en["give.give"] });
    // One agent known: it is the choice already.
    await within(dialog).findByRole("radio", { name: /^claude/i, checked: true });
    await userEvent.click(give);
    await within(dialog).findByText(/^Given to claude\./i);
    const text = decode(await storage.read("Inbox.md")) ?? "";
    const lines = text.split("\n");
    expect(lines[1]).toMatch(/^- \[ \] Pick a CMS @assign\(agent:claude\) @id\(t-[a-z0-9]+\)$/u);
    expect(lines.slice(2)).toEqual(["  Context:", "    * ask Sam first  ", "    - [[Gone note]] — was the plan", "    - [[Budget]] — the numbers", "- [ ] Summarise the week @assign(agent:claude)", ""]);
  });

  it("Give to the agent a task without an @id is already assigned to ends with the ready prompt", async () => {
    // app-ui#1: with nothing to write the core gave no `@id` and Give stopped without a word.
    const { core, storage, vault } = await realCore(NOTES);
    const row = (await core.getTask({ vault: vault.id, path: "Inbox.md" as never, line: 8, id: null })).task;
    expect(row.id).toBeNull();
    render(wrap(core, <GiveDialog row={row} onClose={() => undefined} />, vault));
    const dialog = await screen.findByRole("dialog", { name: "Give “Summarise the week” to an agent" });
    await within(dialog).findByRole("radio", { name: /^claude/i, checked: true });
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.give"] }));
    await within(dialog).findByText(/^Given to claude\./i);
    const lines = (decode(await storage.read("Inbox.md")) ?? "").split("\n");
    expect(lines[7]).toMatch(/^- \[ \] Summarise the week @assign\(agent:claude\) @id\(t-[a-z0-9]+\)$/u);
  });

  it("Give writes a note for the agent as a bullet without a link and takes one off by its text", async () => {
    // Decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links: the
    // person's text goes to the agent word for word, so the dialog can add it.
    const { core, storage, vault, dialog } = await giveOverRealCore();
    // The unlinked bullet and the link to no note are listed as written.
    await within(dialog).findByText("ask Sam first");
    expect(within(dialog).getByText("[[Gone note]] — was the plan")).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: "Remove ask Sam first from the context" }));
    await userEvent.type(within(dialog).getByRole("textbox", { name: en["give.note"] }), "Venues near the station only{Enter}");
    await within(dialog).findByRole("radio", { name: /^claude/iu, checked: true });
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.give"] }));
    await within(dialog).findByText(/^Given to claude\./iu);
    const lines = (decode(await storage.read("Inbox.md")) ?? "").split("\n");
    expect(lines.slice(2, 7)).toEqual(["  Context:", "    - [[Gone note]] — was the plan", "    - [[Budget]] — the numbers", "    - [[Brief]]", "    - Venues near the station only"]);
    // The agent's pack gives it word for word, and the notes as links, never their text.
    const pack = await core.getTaskContext({ vault: vault.id, path: "Inbox.md" as never, line: 2, id: null }, {});
    const attached = pack.items.filter((i) => i.tier === "attached").map((i) => [i.kind, i.kind === "text" ? i.text : i.title]);
    expect(attached).toEqual([
      ["text", "[[Gone note]] — was the plan"],
      ["note", "Budget"],
      ["note", "Brief"],
      ["text", "Venues near the station only"],
    ]);
    expect(pack.items.some((i) => i.text.includes("Venues up to 2,000."))).toBe(false);
  });

  it("Edit context keeps them too when an item is removed", async () => {
    const { core, storage, vault } = await realCore(NOTES);
    const row = await taskRow(core, vault);
    let closed = false;
    render(
      wrap(
        core,
        <EditContextDialog
          row={row}
          onClose={() => {
            closed = true;
          }}
        />,
        vault,
      ),
    );
    const dialog = await screen.findByRole("dialog", { name: "Context for “Pick a CMS”" });
    await userEvent.click(await within(dialog).findByRole("button", { name: "Remove Budget from the context" }));
    await within(dialog).findByRole("button", { name: "Put Budget back" });
    await userEvent.click(within(dialog).getByRole("button", { name: en["give.save"] }));
    await expect.poll(() => closed).toBe(true);
    // The task gets an `@id` with the write (R-3.10.34); every other line is as it was.
    const text = (decode(await storage.read("Inbox.md")) ?? "").replace(/ @id\(t-[a-z0-9]+\)$/mu, "");
    expect(text).toBe(INBOX.replace("    - [[Budget]] — the numbers\n", ""));
  });
});
