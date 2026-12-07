// SPDX-License-Identifier: AGPL-3.0-or-later
// A task's comments in the app (docs/proposals/task-comments-and-notes.md step 4; product owner,
// 2026-12-06: "adding comments to a task ... a good way to record the outcome for agents"): the
// thread in the detail panel (R-3.6.162), the app's own comments edited and deleted, a comment
// changed meanwhile said in place (R-3.6.163), and "Comment…" in a task's menu (R-3.6.164).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { ApplyResult, NotePath, Op, TaskComment } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { deferred } from "../../test/deferred";
import { agentOf, keyOf, okResult, refOf, VAULT, type FakeCore } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";
import { commentKeys, commentMarks, commentTime, editedIndex } from "./TaskComments";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const TITLE = "Pick a CMS #web";

const AGENT: TaskComment = { at: "2026-12-06 14:02", author: "agent:claude", text: "5 venues found; see [[Landing page]]", line: 10, last_line: 10 };
const OWN: TaskComment = { at: "2026-12-06 15:10", author: "app", text: "Go with Hall B\n\nThe others are too small.", line: 11, last_line: 13 };
const PERSON: TaskComment = { at: "2026-12-06 16:00", author: "wille", text: "Agreed", line: 14, last_line: 14 };
const LOG: TaskComment = { at: null, author: null, text: "Started on the venue list", line: 9, last_line: 9 };
const OWN_LATER: TaskComment = { at: "2026-12-06 15:40", author: "app", text: "Hall B confirmed", line: 14, last_line: 14 };

function demo(comments: readonly TaskComment[] = [LOG, AGENT, OWN, PERSON]): FakeCore {
  const core = createDemoCore({ conflicts: false });
  const row = present(core.data.tasks["today"]?.[0]);
  const key = keyOf(refOf(row));
  core.data.details[key] = { ...present(core.data.details[key]), comments };
  core.data.agents = [agentOf("claude", { label: "Claude Code", color: "violet" })];
  core.data.links[`${VAULT.id}|${row.path}|Landing page`] = { note: "Landing page.md" as NotePath };
  return core;
}

/** Replaces the opened task's comments, as a write here or on another device would. */
function setComments(core: FakeCore, comments: readonly TaskComment[]) {
  const row = present(core.data.tasks["today"]?.[0]);
  const key = keyOf(refOf(row));
  core.data.details[key] = { ...present(core.data.details[key]), comments };
}

/** Tells the app the task's note changed on disk, so the panel reads it again. */
function changed(core: FakeCore) {
  const row = present(core.data.tasks["today"]?.[0]);
  act(() => {
    core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: [row.path] });
  });
}

/** Holds the next write until `finish` is called with its result. */
function holdNextWrite(core: FakeCore) {
  const held = deferred<ApplyResult>();
  const write = vi.spyOn(core, "applyOps").mockImplementationOnce((_vault, ops) => {
    core.applied.push({ vault: VAULT.id, ops });
    return held.promise;
  });
  return { write, finish: held.resolve };
}

/** Opens the edit of the app's comment written at `at` and types `typed` at its end; its field. */
async function editAndType(section: HTMLElement, at: string | null, typed: string) {
  const time = present(shownTime(section, at ?? ""));
  await userEvent.click(within(section).getByRole("button", { name: say("comments.editLabel", { time }) }));
  const field = within(section).getByRole("combobox", { name: en["comments.editField"] });
  await userEvent.type(field, typed);
  return field;
}

/** The ops written, all calls together. */
const written = (core: FakeCore): Op[] => core.applied.flatMap((a) => a.ops);

async function openPanel(core = demo()) {
  window.location.hash = "#/today";
  renderApp({ core });
  const list = await screen.findByRole("tree", { name: en["nav.today"] });
  await within(list).findByText("Pick a CMS");
  const row = present(core.data.tasks["today"]?.[0]);
  await userEvent.click(screen.getByRole("button", { name: say("task.openDetails", { title: TITLE }) }));
  const panel = await screen.findByRole("complementary", { name: TITLE });
  const section = await within(panel).findByRole("region", { name: en["comments.title"] });
  return { core, row, list, section };
}

/** The thread's list, by its heading. */
const thread = (section: HTMLElement) => within(section).getByRole("list", { name: en["comments.title"] });

/** The time a comment shows, as the panel formats it (`formatDue` in the test's locale). */
const shownTime = (section: HTMLElement, at: string) => present(section.querySelector(`time[datetime="${at.replace(" ", "T")}"]`)).textContent;

describe("R-3.6.162: the thread in the detail panel", () => {
  it("lists every comment oldest first, each with its author, time and text; a work log entry shows its text alone", async () => {
    const { section } = await openPanel();
    const items = within(thread(section)).getAllByRole("listitem");
    expect(items).toHaveLength(4);
    // The Log: entry has no author or time: only its text.
    expect(items[0]?.querySelector(".comment__meta")).toBeNull();
    expect(items[0]).toHaveTextContent("Started on the venue list");
    // An agent by its display name, marked as an agent, with its mark.
    expect(within(present(items[1])).getByText("Claude Code (agent)")).toBeInTheDocument();
    expect(items[1]?.querySelector(".agent-mark--violet")).not.toBeNull();
    // The app's own as "You" (assumed 2026-12-07, not confirmed); a person's handle as written.
    expect(within(present(items[2])).getByText(en["comments.you"])).toBeInTheDocument();
    expect(within(present(items[3])).getByText("wille")).toBeInTheDocument();
    // The time, formatted for the locale, with the time as written in `datetime`.
    const time = present(items[1]?.querySelector("time"));
    expect(time).toHaveAttribute("datetime", "2026-12-06T14:02");
    expect(time.textContent).toMatch(/6/u);
    expect(time.textContent).toMatch(/2:02/u);
    // Several lines, a blank one kept.
    expect(items[2]?.querySelector(".comment__text")?.textContent).toBe("Go with Hall B\n\nThe others are too small.");
  });

  it("shows a comment's [[link]] as a link that opens the note", async () => {
    const { section } = await openPanel();
    const link = await within(thread(section)).findByRole("link", { name: /Landing page/u });
    await userEvent.click(link);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Landing%20page.md");
    });
  });

  it("says so when there are none", async () => {
    const { section } = await openPanel(demo([]));
    expect(within(section).getByText(en["comments.none"])).toBeInTheDocument();
    expect(within(section).queryByRole("list")).toBeNull();
  });
});

describe("R-3.6.162: Add a comment", () => {
  it("writes several lines on Ctrl+Enter (Enter starts a new line) and empties the box", async () => {
    const { core, row, section } = await openPanel();
    const box = within(section).getByRole("combobox", { name: en["comments.add"] });
    expect(within(section).getByRole("button", { name: en["comments.post"] })).toBeDisabled();
    await userEvent.type(box, "Booked Hall B{Enter}for Friday");
    expect(written(core)).toEqual([]);
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => {
      expect(written(core)).toEqual([{ kind: "add_comment", task: refOf(row), text: "Booked Hall B\nfor Friday" }]);
    });
    await waitFor(() => {
      expect(box).toHaveValue("");
    });
  });

  it("writes on the button too, and nothing for a blank text", async () => {
    const { core, row, section } = await openPanel();
    const box = within(section).getByRole("combobox", { name: en["comments.add"] });
    await userEvent.type(box, "   ");
    await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
    expect(written(core)).toEqual([]);
    await userEvent.type(box, "Done");
    await userEvent.click(within(section).getByRole("button", { name: en["comments.post"] }));
    await waitFor(() => {
      expect(written(core)).toEqual([{ kind: "add_comment", task: refOf(row), text: "   Done" }]);
    });
  });

  it("keeps the text when the write fails", async () => {
    const { core, section } = await openPanel();
    core.failNext("applyOps", new CoreError("io"));
    const box = within(section).getByRole("combobox", { name: en["comments.add"] });
    await userEvent.type(box, "Keep me{Control>}{Enter}{/Control}");
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    expect(box).toHaveValue("Keep me");
  });

  it("keeps what was typed after Ctrl+Enter while the comment was being written", async () => {
    const { core, row, section } = await openPanel();
    const box = within(section).getByRole("combobox", { name: en["comments.add"] });
    const held = holdNextWrite(core);
    await userEvent.type(box, "Done{Control>}{Enter}{/Control}");
    await waitFor(() => {
      expect(held.write).toHaveBeenCalledTimes(1);
    });
    await userEvent.type(box, " Next one");
    held.finish(okResult());
    await waitFor(() => {
      expect(box).toHaveValue(" Next one");
    });
    expect(written(core)).toEqual([{ kind: "add_comment", task: refOf(row), text: "Done" }]);
  });

  it("keeps a half-written comment when the task moves down a line in its note", async () => {
    const { core, section } = await openPanel();
    const box = within(section).getByRole("combobox", { name: en["comments.add"] });
    await userEvent.type(box, "Half written");
    // A line added above the task in its note: the task, its details and its comments move down.
    const row = present(core.data.tasks["today"]?.[0]);
    const moved = { ...row, line: row.line + 1 };
    const detail = present(core.data.details[keyOf(refOf(row))]);
    core.data.details[keyOf(refOf(moved))] = { ...detail, task: moved, comments: detail.comments.map((c) => ({ ...c, line: c.line + 1, last_line: c.last_line + 1 })) };
    core.data.tasks["today"] = [moved, ...(core.data.tasks["today"] ?? []).slice(1)];
    const asked = vi.spyOn(core, "getTask");
    changed(core);
    await waitFor(() => {
      expect(asked.mock.calls.some(([ref]) => ref.line === moved.line)).toBe(true);
    });
    await waitFor(() => {
      expect(within(screen.getByRole("complementary", { name: TITLE })).getByRole("combobox", { name: en["comments.add"] })).toHaveValue("Half written");
    });
    expect(screen.getByRole("complementary", { name: TITLE })).not.toHaveTextContent(en["list.loading"]);
    // Its writes go to where it is now.
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => {
      expect(written(core)).toEqual([{ kind: "add_comment", task: refOf(moved), text: "Half written" }]);
    });
  });

  it("offers notes on [[; Enter completes the link instead of a new line", async () => {
    const { section } = await openPanel();
    const box = within(section).getByRole("combobox", { name: en["comments.add"] });
    await userEvent.type(box, "See [[[[land");
    const list = await within(section).findByRole("listbox", { name: en["taskNotes.suggestions"] });
    await within(list).findByText("Landing page");
    expect(box).toHaveAttribute("aria-expanded", "true");
    await userEvent.keyboard("{Enter}");
    expect(box).toHaveValue("See [[Landing page]]");
  });
});

describe("R-3.6.163: the app's own comments are edited and deleted, no one else's", () => {
  it("offers Edit and Delete only on the app's own comment", async () => {
    const { section } = await openPanel();
    const time = present(shownTime(section, OWN.at ?? ""));
    expect(within(section).getAllByRole("button", { name: /^Edit your comment/u })).toHaveLength(1);
    expect(within(section).getAllByRole("button", { name: /^Delete your comment/u })).toHaveLength(1);
    expect(within(section).getByRole("button", { name: say("comments.editLabel", { time }) })).toBeInTheDocument();
    const items = within(thread(section)).getAllByRole("listitem");
    for (const i of [0, 1, 3]) expect(within(present(items[i])).queryAllByRole("button")).toEqual([]);
  });

  it("edits with the text as read as `expected`; Escape cancels writing nothing", async () => {
    const { core, row, section } = await openPanel();
    const time = present(shownTime(section, OWN.at ?? ""));
    await userEvent.click(within(section).getByRole("button", { name: say("comments.editLabel", { time }) }));
    let field = within(section).getByRole("combobox", { name: en["comments.editField"] });
    expect(field).toHaveFocus();
    expect(field).toHaveValue(OWN.text);
    await userEvent.keyboard("{Escape}");
    expect(within(section).queryByRole("combobox", { name: en["comments.editField"] })).toBeNull();
    expect(written(core)).toEqual([]);

    await userEvent.click(within(section).getByRole("button", { name: say("comments.editLabel", { time }) }));
    field = within(section).getByRole("combobox", { name: en["comments.editField"] });
    await userEvent.clear(field);
    await userEvent.type(field, "Go with Hall A");
    await userEvent.click(within(section).getByRole("button", { name: en["comments.save"] }));
    await waitFor(() => {
      expect(written(core)).toEqual([{ kind: "edit_comment", task: refOf(row), index: 2, text: "Go with Hall A", expected: OWN.text }]);
    });
    await waitFor(() => {
      expect(within(section).queryByRole("combobox", { name: en["comments.editField"] })).toBeNull();
    });
  });

  it("deletes with the text as read, and offers Undo", async () => {
    const { core, row, section } = await openPanel();
    core.result = () => okResult({ change: "c-deleted" });
    const time = present(shownTime(section, OWN.at ?? ""));
    await userEvent.click(within(section).getByRole("button", { name: say("comments.deleteLabel", { time }) }));
    await waitFor(() => {
      expect(written(core)).toEqual([{ kind: "delete_comment", task: refOf(row), index: 2, expected: OWN.text }]);
    });
    expect(await screen.findByText(en["comments.deleted"])).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toEqual(["c-deleted"]);
    });
  });

  it("says in place when the comment was changed meanwhile, and reads the thread again", async () => {
    const { core, section } = await openPanel();
    await editAndType(section, OWN.at, " now");
    // Meanwhile another device changed it: the core finds another text than `expected`.
    const row = present(core.data.tasks["today"]?.[0]);
    const key = keyOf(refOf(row));
    core.data.details[key] = { ...present(core.data.details[key]), comments: [LOG, AGENT, { ...OWN, text: "Go with Hall C" }, PERSON] };
    core.failNext("applyOps", new CoreError("conflict"));
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(await within(section).findByRole("alert")).toHaveTextContent(en["comments.changed"]);
    // No generic toast: it is said where it happened.
    expect(screen.queryByText(en["error.conflict"])).toBeNull();
    expect(within(section).queryByRole("combobox", { name: en["comments.editField"] })).toBeNull();
    expect(await within(thread(section)).findByText("Go with Hall C")).toBeInTheDocument();
  });

  it("keeps an open edit on its comment, with what was typed, when another of the app's comments is deleted", async () => {
    const { core, row, section } = await openPanel(demo([LOG, AGENT, OWN, OWN_LATER, PERSON]));
    await editAndType(section, OWN_LATER.at, " for Friday");
    // Delete the earlier one while the edit is open: the thread is read again, one shorter.
    core.result = () => {
      setComments(core, [LOG, AGENT, OWN_LATER, PERSON]);
      return okResult();
    };
    const time = present(shownTime(section, OWN.at ?? ""));
    await userEvent.click(within(section).getByRole("button", { name: say("comments.deleteLabel", { time }) }));
    await waitFor(() => {
      expect(within(thread(section)).getAllByRole("listitem")).toHaveLength(4);
    });
    const box = within(section).getByRole("combobox", { name: en["comments.editField"] });
    expect(box).toHaveValue(`${OWN_LATER.text} for Friday`);
    // Still on its own comment: the person's comment is shown as read.
    expect(within(thread(section)).getByText(PERSON.text)).toBeInTheDocument();
    core.result = () => okResult();
    await userEvent.click(within(section).getByRole("button", { name: en["comments.save"] }));
    await waitFor(() => {
      expect(written(core).at(-1)).toEqual({ kind: "edit_comment", task: refOf(row), index: 2, text: `${OWN_LATER.text} for Friday`, expected: OWN_LATER.text });
    });
  });

  it("keeps an open edit's text when lines move above the comments (a Context link added)", async () => {
    const { core, section } = await openPanel();
    await editAndType(section, OWN.at, " now");
    setComments(
      core,
      [LOG, AGENT, OWN, PERSON].map((c) => ({ ...c, line: c.line + 3, last_line: c.last_line + 3 })),
    );
    const asked = vi.spyOn(core, "getTask");
    changed(core);
    await waitFor(() => {
      expect(asked).toHaveBeenCalled();
    });
    await waitFor(() => {
      expect(within(section).getByRole("combobox", { name: en["comments.editField"] })).toHaveValue(`${OWN.text} now`);
    });
  });

  it("closes the edit when its comment is gone", async () => {
    const { core, section } = await openPanel();
    const time = present(shownTime(section, OWN.at ?? ""));
    await userEvent.click(within(section).getByRole("button", { name: say("comments.editLabel", { time }) }));
    setComments(core, [LOG, AGENT, PERSON]);
    changed(core);
    await waitFor(() => {
      expect(within(section).queryByRole("combobox", { name: en["comments.editField"] })).toBeNull();
    });
    expect(within(thread(section)).getAllByRole("listitem")).toHaveLength(3);
    // Gone, not changed: nothing to show as it reads now.
    expect(within(section).queryByRole("alert")).toBeNull();
  });

  it("says in place when the edited comment changed on another device while another of the app's has its time", async () => {
    const SAME_MINUTE: TaskComment = { ...OWN_LATER, at: OWN.at, line: 14, last_line: 14 };
    const { core, section } = await openPanel(demo([LOG, AGENT, OWN, SAME_MINUTE, PERSON]));
    // Both are the app's from the same minute: the later one's Edit.
    const time = present(shownTime(section, OWN.at ?? ""));
    const edits = within(section).getAllByRole("button", { name: say("comments.editLabel", { time }) });
    await userEvent.click(present(edits[1]));
    await userEvent.type(within(section).getByRole("combobox", { name: en["comments.editField"] }), " now");
    setComments(core, [LOG, AGENT, OWN, { ...SAME_MINUTE, text: "Hall C confirmed" }, PERSON]);
    changed(core);
    await waitFor(() => {
      expect(within(section).queryByRole("combobox", { name: en["comments.editField"] })).toBeNull();
    });
    expect(within(section).getByRole("alert")).toHaveTextContent(en["comments.changed"]);
    expect(within(thread(section)).getByText("Hall C confirmed")).toBeInTheDocument();
  });

  it("words the core's refusal of another author's comment", async () => {
    const { core, section } = await openPanel();
    const time = present(shownTime(section, OWN.at ?? ""));
    core.failNext("applyOps", new CoreError("invalid", "not the author", undefined, { kind: "notOwnComment", index: 2, author: "agent:claude" }));
    await userEvent.click(within(section).getByRole("button", { name: say("comments.deleteLabel", { time }) }));
    expect(await screen.findByText(en["error.notOwnComment"])).toBeInTheDocument();
  });
});

describe("R-3.6.164: Comment… in a task's menu", () => {
  it("opens the task's details with the focus in the add box, from the … menu and the right-click menu", async () => {
    window.location.hash = "#/today";
    renderApp({ core: demo() });
    const list = await screen.findByRole("tree", { name: en["nav.today"] });
    await within(list).findByText("Pick a CMS");
    await userEvent.click(screen.getByRole("button", { name: say("task.action.more", { title: TITLE }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["comments.menu"] }));
    const panel = await screen.findByRole("complementary", { name: TITLE });
    await waitFor(() => {
      expect(within(panel).getByRole("combobox", { name: en["comments.add"] })).toHaveFocus();
    });

    // Again from the right-click menu, once the focus has moved on.
    within(panel).getByRole("button", { name: en["detail.close"] }).focus();
    fireEvent.contextMenu(within(list).getByText("Pick a CMS"), { clientX: 200, clientY: 120 });
    await userEvent.click(await screen.findByRole("menuitem", { name: en["comments.menu"] }));
    await waitFor(() => {
      expect(within(screen.getByRole("complementary", { name: TITLE })).getByRole("combobox", { name: en["comments.add"] })).toHaveFocus();
    });
  });
});

describe("editedIndex and commentKeys", () => {
  const edited = (index: number, c: TaskComment) => ({ index, at: c.at, author: c.author, text: c.text });

  it("finds the edited comment by its time, author and text, wherever it is now", () => {
    expect(editedIndex([LOG, AGENT, OWN, PERSON], edited(2, OWN))).toBe(2);
    expect(editedIndex([LOG, OWN, PERSON], edited(2, OWN))).toBe(1);
    // Its text changed meanwhile: the only one with its time and author (the save meets the conflict).
    expect(editedIndex([LOG, AGENT, { ...OWN, text: "Hall C" }, PERSON], edited(2, OWN))).toBe(2);
    // Gone.
    expect(editedIndex([LOG, AGENT, PERSON], edited(2, OWN))).toBeNull();
    // Two alike: the nearest to where it was.
    expect(editedIndex([OWN, AGENT, OWN, OWN], edited(2, OWN))).toBe(2);
    expect(editedIndex([OWN, AGENT, PERSON, OWN], edited(2, OWN))).toBe(3);
    // Two with its time and author, neither with its text: none is guessed.
    expect(editedIndex([{ ...OWN, text: "a" }, { ...OWN, text: "b" }], edited(0, OWN))).toBeNull();
  });

  it("keys comments without their lines or places, alike ones apart, the edited one fixed", () => {
    const keys = commentKeys([LOG, AGENT, OWN, PERSON], null);
    const moved = commentKeys([LOG, AGENT, OWN, PERSON].map((c) => ({ ...c, line: c.line + 2 })), null);
    expect(moved).toEqual(keys);
    expect(commentKeys([LOG, OWN, PERSON], null)).toEqual([keys[0], keys[2], keys[3]]);
    expect(new Set(commentKeys([OWN, OWN], null)).size).toBe(2);
    expect(commentKeys([LOG, AGENT, OWN, PERSON], 2)[2]).toBe("editing");
  });
});

describe("commentTime and commentMarks", () => {
  it("reads a comment's time as written, and nothing else", () => {
    expect(commentTime("2026-12-06 14:02")).toEqual({ date: "2026-12-06", time: "14:02" });
    expect(commentTime(null)).toBeNull();
    expect(commentTime("2026-12-06")).toBeNull();
    expect(commentTime("yesterday 14:02")).toBeNull();
  });

  it("gives each link of the core's parse as a chip's mark", () => {
    expect(
      commentMarks({ links: [{ kind: "heading", syntax: "wiki", target: "Venues", heading: "Shortlist", text: "list", span: { start: 4, end: 30 } }] }),
    ).toEqual([
      {
        kind: "link",
        span: { start: 4, end: 30 },
        target: "Venues",
        link: { kind: "heading", syntax: "wiki", target: "Venues" },
        heading: "Shortlist",
        text: "list",
      },
    ]);
  });
});
