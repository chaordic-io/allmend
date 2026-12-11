// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.13, R-3.6.14 (docs/decisions/2026-11-28-links-in-a-task-title-open-on-a-click-the-rest-of-the-title-.md):
// a link in a task row's title opens on a click (Ctrl/Cmd+click too) and Mod+Enter opens the
// first one; a click anywhere else on the title, the space after the text included, edits it.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { LinkRef, NotePath, TaskId, TaskRow, TitleMark } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { formatHash } from "../../routing/routes";
import { coreParse } from "../../test/coreParse";
import { createDemoCore } from "../../test/demoData";
import { detailOf, keyOf, refOf, task, VAULT, type FakeCore } from "../../test/fakeCore";
import { createFakePlatform, present, renderApp, type FakePlatform } from "../../test/render";
import { settle } from "../../test/settle";
import type { Platform } from "../../shortcuts/keymap";
import type { PdfDocument } from "../attachments/pdf";
import { ERROR_MESSAGES } from "../errors";
import { firstLink, isWebAddress, openableLink } from "./titleLinks";

// The in-app viewer's pdf.js, which jsdom can't run (R-3.6.37).
vi.mock("../attachments/pdf", () => ({
  openPdf: (): Promise<PdfDocument> => Promise.resolve({ pages: 1, render: () => Promise.resolve(), destroy: () => undefined }),
}));

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);

/** A link mark over `written` in `title` (ASCII), as the core marks it, with the link's own text. */
function linkMark(title: string, written: string, link: LinkRef, text: string | null = null): TitleMark {
  const start = title.indexOf(written);
  if (start < 0) throw new Error(`${written} is not in ${title}`);
  return { kind: "link", span: { start, end: start + written.length }, target: link.target, link, text };
}

const NOTE_LINK: LinkRef = { kind: "note", syntax: "wiki", target: "Landing page" };
const WEB_LINK: LinkRef = { kind: "external", syntax: "markdown", target: "https://example.com/docs" };
const TASK_LINK: LinkRef = { kind: "task", syntax: "wiki", target: "t-abcd" };
const MAIL_LINK: LinkRef = { kind: "external", syntax: "markdown", target: "mailto:sam@example.com" };

const MIXED = "Read [[Landing page]] see [docs](https://example.com/docs) for [[@t-abcd]]";
const ONLY_LINK = "[[Landing page]]";
const MAIL = "Write [Sam](mailto:sam@example.com)";
const PLAIN = "Water the plants";
const SITE = "projects/site.md" as NotePath;

// R-3.6.96 (decision 2026-11-30-linking-is-made-friendlier-chips-a-preview-card-one-picker-a): a
// title's link is a chip as in the editor, showing its text, else what it points at, and named by
// its kind; before, it showed and was named by its target.
const NOTE_NAME = say("link.chip.note", { text: "Landing page" });
const WEB_NAME = say("link.chip.web", { text: "docs" });
const TASK_NAME = say("link.chip.task", { text: "Ship it" });
const MIXED_SHOWN = "Read Landing page see docs for Ship it";

function rows(): TaskRow[] {
  return [
    task(MIXED, {
      title_marks: [linkMark(MIXED, "[[Landing page]]", NOTE_LINK), linkMark(MIXED, "[docs](https://example.com/docs)", WEB_LINK, "docs"), linkMark(MIXED, "[[@t-abcd]]", TASK_LINK)],
    }),
    task(ONLY_LINK, { title_marks: [linkMark(ONLY_LINK, ONLY_LINK, NOTE_LINK)] }),
    task(MAIL, { title_marks: [linkMark(MAIL, "[Sam](mailto:sam@example.com)", MAIL_LINK, "Sam")] }),
    task(PLAIN),
  ];
}

async function openInbox(keyboard: Platform = "other", { extra = [], platform = createFakePlatform() }: { extra?: TaskRow[]; platform?: FakePlatform } = {}) {
  window.location.hash = "#/inbox";
  const core: FakeCore = createDemoCore({ conflicts: false });
  const listed = [...rows(), ...extra];
  core.data.tasks["inbox"] = listed;
  const from = listed[0]?.path ?? ("Inbox.md" as NotePath);
  core.data.links[`${VAULT.id}|${from}|Landing page`] = { note: "Landing page.md" as NotePath };
  core.data.links[`${VAULT.id}|${from}|t-abcd`] = { task: [SITE, 0] };
  // The linked task, in its own note: what the link's task opens.
  const text = "# Site\n\n- [ ] Ship it @id(t-abcd)\n";
  core.data.notes[SITE] = { text, parsed: coreParse(SITE, text), hash: "h-site" };
  const target = task("Ship it", { path: SITE, line: 3, id: "t-abcd" as TaskId, note_title: "Site" });
  core.data.details[keyOf(refOf(target))] = detailOf(target);
  // The vault files the file links name (FILES_ROW).
  core.data.links[`${VAULT.id}|${from}|spec.pdf`] = { file: "attachments/spec.pdf" as NotePath };
  core.data.links[`${VAULT.id}|${from}|notes.txt`] = { file: "attachments/notes.txt" as NotePath };
  core.data.files["attachments/spec.pdf"] = new Uint8Array([0x25, 0x50]);
  // What the links point at, as the core's `linkStates` gives it (R-3.6.96).
  core.data.linkStates["Landing page"] = { kind: "note", path: "Landing page.md" as NotePath, title: "Landing page", heading_found: null };
  core.data.linkStates["t-abcd"] = { kind: "task", path: SITE, line: 3, title: "Ship it", status: "open", status_name: null, blocked: false, held_by: [] };
  core.data.linkStates["spec.pdf"] = { kind: "file", path: "attachments/spec.pdf" as NotePath, file_kind: "pdf" };
  core.data.linkStates["notes.txt"] = { kind: "file", path: "attachments/notes.txt" as NotePath, file_kind: "other" };
  // The states come late, as on a busy machine: a test that doesn't wait for them fails every
  // time instead of now and then.
  const states = core.linkStates.bind(core);
  core.linkStates = (...args) =>
    new Promise((resolve) => {
      setTimeout(() => {
        void states(...args).then(resolve);
      }, 50);
    });
  const view = renderApp({ core, platform, keyboard });
  const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
  await within(list).findAllByRole("link", { name: NOTE_NAME, description: say("task.openLink", { target: "Landing page" }) });
  // Until the list's one linkStates answer lands, every chip is named as a note ("Note: t-abcd"):
  // wait for a name only that answer gives, or a test races it (the flaky "File: spec.pdf" and
  // "edits the title on a click on its text", 2026-11-30).
  await within(list).findAllByRole("link", { name: say("link.chip.task", { text: "Ship it" }) });
  return { ...view, core, platform, list };
}

/** The task detail panel, once it is open. */
const detailPanel = (): HTMLElement => {
  const panel = document.querySelector<HTMLElement>("aside.detail");
  if (panel === null) throw new Error("no detail panel");
  return panel;
};
// The title field is a combobox: it suggests links (R-3.6.98, friendlier-linking §Q13).
const editField = () => screen.queryByRole("combobox", { name: en["task.editTitle"] });
const rowOf = (list: HTMLElement, title: string) => {
  const row = within(list)
    .getAllByRole("treeitem")
    .find((option) => option.querySelector(".task__title")?.textContent === title);
  if (row === undefined) throw new Error(`no row ${title}`);
  return row;
};

describe("R-3.6.13: links in a task row's title open on a click", () => {
  it("opens a note link in the editor without editing the title", async () => {
    const { list } = await openInbox();
    const row = rowOf(list, MIXED_SHOWN);
    await userEvent.click(within(row).getByRole("link", { name: NOTE_NAME }));
    await waitFor(() => {
      expect(window.location.hash).toBe(formatHash({ section: "notes", path: "Landing page.md" }));
    });
    expect(editField()).toBeNull();
  });

  it("opens a web link in the browser on a click and on Ctrl+click, editing nothing", async () => {
    const { list, platform } = await openInbox();
    const link = within(list).getByRole("link", { name: WEB_NAME });
    expect(link).toHaveAttribute("href", "https://example.com/docs");
    expect(link).toHaveAttribute("title", say("task.openLink", { target: "https://example.com/docs" }));
    await userEvent.click(link);
    await userEvent.keyboard("{Control>}");
    await userEvent.click(link);
    await userEvent.keyboard("{/Control}");
    fireEvent.click(link, { metaKey: true });
    expect(platform.openedLinks).toEqual(["https://example.com/docs", "https://example.com/docs", "https://example.com/docs"]);
    expect(editField()).toBeNull();
    expect(window.location.hash).toBe("#/inbox");
  });

  it("opens a task link as that task's details", async () => {
    const { list } = await openInbox();
    await userEvent.click(within(list).getByRole("link", { name: TASK_NAME }));
    const panel = await waitFor(() => detailPanel());
    expect(await within(panel).findByText("Ship it")).toBeInTheDocument();
    expect(editField()).toBeNull();
  });

  it("edits the title on a click on its text", async () => {
    const { list, core } = await openInbox();
    const row = rowOf(list, MIXED_SHOWN);
    await userEvent.click(within(row).getByText(/^Read/));
    const field = editField();
    expect(field).toHaveValue(MIXED);
    expect(core.applied).toEqual([]);
  });

  it("edits the title on a click after its text, also when the title is only a link", async () => {
    const { list } = await openInbox();
    // The title area beyond the text is the edit button lying under it.
    await userEvent.click(within(rowOf(list, PLAIN)).getByRole("button", { name: say("task.editTitleOf", { title: PLAIN }) }));
    expect(editField()).toHaveValue(PLAIN);
    fireEvent.keyDown(present(editField()), { key: "Escape" });
    const only = rowOf(list, "Landing page");
    fireEvent.click(present(only.querySelector(".task__title")));
    expect(editField()).toHaveValue(ONLY_LINK);
    expect(window.location.hash).toBe("#/inbox");
    // The edit reads the task's description for its box (R-3.6.167): let that load finish.
    await settle();
  });

  it("keeps a link that isn't a web address (mailto:) a chip that is no link, which edits on a click", async () => {
    const { list, platform } = await openInbox();
    // R-3.6.96: its chip shows its text; before, its target as marked text.
    const row = rowOf(list, "Write Sam");
    expect(within(row).queryByRole("link")).toBeNull();
    expect(within(row).getByRole("img", { name: say("link.chip.web", { text: "Sam" }) })).toHaveClass("cm-link-chip");
    await userEvent.click(within(row).getByText("Sam"));
    expect(editField()).toHaveValue(MAIL);
    expect(platform.openedLinks).toEqual([]);
  });

  it("nests no interactive element in another: the links are beside the edit button, not in it", async () => {
    const { list } = await openInbox();
    expect(list.querySelectorAll("button a, button button, button input, button [role='link'], a button, a a").length).toBe(0);
    for (const link of within(list).getAllByRole("link")) {
      expect(link.closest("button")).toBeNull();
      expect(link).toHaveAttribute("tabindex", "-1");
    }
    expect(within(list).getAllByRole("button", { name: /^Edit “/ })).toHaveLength(4);
  });
});

const PDF_LINK: LinkRef = { kind: "note", syntax: "wiki", target: "spec.pdf" };
const TEXT_LINK: LinkRef = { kind: "note", syntax: "wiki", target: "notes.txt" };
const LOST_LINK: LinkRef = { kind: "note", syntax: "wiki", target: "Nowhere" };
const FILES = "Review [[spec.pdf]] and [[notes.txt]]";
const LOST = "Ask [[Nowhere]]";
const extraRows = () => [
  task(FILES, { title_marks: [linkMark(FILES, "[[spec.pdf]]", PDF_LINK), linkMark(FILES, "[[notes.txt]]", TEXT_LINK)] }),
  task(LOST, { title_marks: [linkMark(LOST, "[[Nowhere]]", LOST_LINK)] }),
];

describe("R-3.6.13: the other ways a title link opens, or doesn't", () => {
  it("says so in a toast when the browser can't open a web link", async () => {
    const platform = createFakePlatform();
    platform.openWebLink = () => Promise.reject(new CoreError("invalid", "refused", "url"));
    const { list } = await openInbox("other", { platform });
    await userEvent.click(within(list).getByRole("link", { name: WEB_NAME }));
    const reason = en[ERROR_MESSAGES.invalid];
    expect(await screen.findByText(say("task.openLinkFailed", { target: "https://example.com/docs", reason }))).toBeInTheDocument();
    expect(editField()).toBeNull();
  });

  it("says “<target>” isn't in this vault, and opens nothing, for a link the core can't resolve", async () => {
    // docs/decisions/2026-11-28-second-morning-answers-attachments-capture-history-vault-purge-tables.md:
    // before, such a link opened nothing and said nothing.
    const { list, core } = await openInbox("other", { extra: extraRows() });
    await userEvent.click(within(list).getByRole("link", { name: say("link.chip.missing", { target: "Nowhere" }) }));
    expect(await screen.findByText(say("task.linkMissing", { target: "Nowhere" }))).toBeInTheDocument();
    await settle();
    expect(window.location.hash).toBe("#/inbox");
    expect(editField()).toBeNull();
    expect(document.querySelector(".detail")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(core.applied).toEqual([]);
  });

  it("opens a PDF in the in-app viewer and any other file in the system app, as their cards do (R-3.6.37)", async () => {
    const platform = createFakePlatform();
    const opened: string[] = [];
    platform.openFile = (_vault, path) => {
      opened.push(path);
      return Promise.resolve();
    };
    const { list } = await openInbox("other", { extra: extraRows(), platform });
    await userEvent.click(within(list).getByRole("link", { name: say("link.chip.file", { text: "spec.pdf" }) }));
    const viewer = await screen.findByRole("dialog", { name: "spec.pdf" });
    expect(opened).toEqual([]);
    await userEvent.click(within(viewer).getByRole("button", { name: en["attach.close"] }));
    expect(screen.queryByRole("dialog", { name: "spec.pdf" })).toBeNull();
    await userEvent.click(within(list).getByRole("link", { name: say("link.chip.file", { text: "notes.txt" }) }));
    await waitFor(() => {
      expect(opened).toEqual(["attachments/notes.txt"]);
    });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(window.location.hash).toBe("#/inbox");
  });
});

describe("R-3.6.14: Mod+Enter opens the focused task's first title link", () => {
  it("opens the first link with Ctrl+Enter off macOS", async () => {
    const { list } = await openInbox("other");
    list.focus();
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => {
      expect(window.location.hash).toBe(formatHash({ section: "notes", path: "Landing page.md" }));
    });
  });

  it("opens it with Cmd+Enter on macOS, where Ctrl+Enter does nothing", async () => {
    const { list, platform } = await openInbox("mac");
    list.focus();
    // The second row's only link.
    await userEvent.keyboard("j");
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(window.location.hash).toBe("#/inbox");
    await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
    await waitFor(() => {
      expect(window.location.hash).toBe(formatHash({ section: "notes", path: "Landing page.md" }));
    });
    expect(platform.openedLinks).toEqual([]);
  });

  it("is named in the list's key hint for screen readers: Ctrl+Enter off macOS, ⌘+Enter on macOS", async () => {
    // docs/decisions/2026-11-28-second-morning-answers-attachments-capture-history-vault-purge-tables.md:
    // before, the hint left Mod+Enter out.
    const off = await openInbox("other");
    const hint = say("tasks.keysHint", { mod: en["shortcut.mod"] });
    expect(hint).toContain("Ctrl+Enter");
    expect(screen.getByText(hint)).toHaveClass("visually-hidden");
    off.unmount();
    await openInbox("mac");
    expect(screen.getByText(say("tasks.keysHint", { mod: "⌘" }))).toHaveClass("visually-hidden");
  });

  it("opens nothing on a title without a link, and Enter alone still opens the details", async () => {
    const { list, platform } = await openInbox();
    list.focus();
    await userEvent.keyboard("jjj");
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(window.location.hash).toBe("#/inbox");
    expect(platform.openedLinks).toEqual([]);
    expect(document.querySelector(".detail")).toBeNull();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => detailPanel());
  });
});

describe("which title links open", () => {
  it("opens http and https web addresses only, and every link the core resolves", () => {
    expect(isWebAddress("https://example.com/a")).toBe(true);
    expect(isWebAddress("http://example.com")).toBe(true);
    for (const target of ["mailto:sam@example.com", "file:///etc/passwd", "javascript:alert(1)", "example.com", ""]) expect(isWebAddress(target)).toBe(false);
    const tag: TitleMark = { kind: "tag", span: { start: 0, end: 4 }, target: "web" };
    expect(openableLink(tag)).toBeNull();
    expect(openableLink({ kind: "link", span: { start: 0, end: 4 }, target: "x" })).toBeNull();
    const [mixed, only, mail, plain] = rows();
    expect(mixed && firstLink(mixed)).toEqual(NOTE_LINK);
    expect(only && firstLink(only)).toEqual(NOTE_LINK);
    expect(mail && firstLink(mail)).toBeNull();
    expect(plain && firstLink(plain)).toBeNull();
    // The first link by its place in the title, whatever order the marks come in.
    if (mixed !== undefined) expect(firstLink({ ...mixed, title_marks: [...mixed.title_marks].reverse() })).toEqual(NOTE_LINK);
  });
});
