// A demo vault for component tests and the screenshot page (test-only). Everything here is the
// structured data the core would return; the note text and its spans come from NoteBuilder.
import type { ChangeEntry, Conflict, NotePath, Span, TaskRow, VaultId } from "../core/types";
import { addDays, localDate } from "../shell/tasks/dates";
import { createFakeCore, detailOf, emptyPreview, keyOf, okResult, refOf, task, VAULT, type FakeCore } from "./fakeCore";
import { folder } from "./fakeFolders";
import { NoteBuilder } from "./noteBuilder";

const bytes = (text: string) => new TextEncoder().encode(text).length;

/** Spans of the given phrases in a text, as the capture preview would mark them (test-only). */
function phrases(text: string, found: readonly (readonly [string, "due" | "priority" | "every" | "target" | "assign" | "project"])[], ignored: readonly Span[]) {
  const chips = [];
  for (const [phrase, field] of found) {
    const at = text.indexOf(phrase);
    if (at < 0) continue;
    const span = { start: bytes(text.slice(0, at)), end: bytes(text.slice(0, at + phrase.length)) };
    if (ignored.some((i) => i.start < span.end && span.start < i.end)) continue;
    chips.push({ span, field });
  }
  return chips;
}

/**
 * The Website project's note: its folder's `index.md`, as the core makes projects (R-3.1.36,
 * docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
 */
export const PROJECT_PATH = "projects/Website relaunch/index.md" as NotePath;

export function websiteNote(): ReturnType<NoteBuilder["build"]> {
  const today = localDate(new Date());
  return new NoteBuilder(PROJECT_PATH, "Website relaunch")
    .heading(1, "Website relaunch")
    .paragraph("Launch the new site before the ", { link: "Q1 review" }, ". Design notes live in ", { link: "Landing page" }, ".")
    .blank()
    .heading(2, "Tasks")
    .task({ title: ["Pick a CMS ", { tag: "web" }], tokens: [["due", today], ["p", "high"], ["id", "t-1a2b"]] })
    .task({ title: ["Draft copy for ", { link: "Landing page" }], tokens: [["due", addDays(today, 3)], ["assign", "sam"], ["id", "t-3c4d"]] })
    .task({ title: ["Book photographer"], status: "done", tokens: [["done", addDays(today, -1)], ["id", "t-5e6f"]] })
    .blank()
    .heading(2, "Open this week")
    .query("project:website due:next7d is:open\nsort: due")
    .build();
}

function row(title: string, extra: Partial<TaskRow>): TaskRow {
  return task(title, extra);
}

export function demoTasks() {
  const today = localDate(new Date());
  const website = { key: "website", title: "Website relaunch" };
  const todayRows = [
    row("Pick a CMS #web", {
      path: PROJECT_PATH,
      line: 5,
      due: today,
      priority: "high",
      project: website,
      note_title: "Website relaunch",
      title_marks: [{ kind: "tag", span: { start: 11, end: 15 }, target: "web" }],
    }),
    row("Call Bob about the invoice", { due: addDays(today, -1), priority: "medium", assignees: ["sam"], status_name: "Waiting" }),
    row("Weekly review", {
      due: today,
      due_time: "16:00",
      recurring: true,
      recurrence: { rule: "friday", repeat: { kind: "weekdays", days: ["fri"] }, from_completion: false, next: addDays(today, 7) },
      note_title: "Daily 25 Nov",
      path: "daily/2026-11-25.md" as NotePath,
    }),
    row("Water the plants", { due: today, priority: "low" }),
    // Today is grouped by project (views/Today.md, `group: project`, R-3.6.30): the core lists
    // the project's tasks first, then those with none.
  ].map((r) => ({ ...r, group: "project" as const }));
  const inboxRows = [
    row("Buy a birthday present for Mia", {}),
    row("Read [[Landing page]] draft", { title_marks: [{ kind: "link", span: { start: 5, end: 21 }, target: "Landing page", link: { kind: "note", syntax: "wiki", target: "Landing page" } }], note_title: "Daily 25 Nov", path: "daily/2026-11-25.md" as NotePath }),
    row("Renew passport", { due: addDays(today, 12) }),
  ];
  // Upcoming is grouped by due date, overdue first (R-3.6.30).
  const upcomingRows = [
    row("Renew the domain", { due: addDays(today, -2), priority: "medium" }),
    row("Dentist", { due: addDays(today, 1), due_time: "09:30" }),
    row("Draft copy for [[Landing page]]", {
      path: PROJECT_PATH,
      line: 6,
      due: addDays(today, 3),
      project: website,
      assignees: ["sam"],
      note_title: "Website relaunch",
      title_marks: [{ kind: "link", span: { start: 15, end: 31 }, target: "Landing page", link: { kind: "note", syntax: "wiki", target: "Landing page" } }],
    }),
    row("Quarterly taxes", {
      due: addDays(today, 9),
      priority: "high",
      recurring: true,
      recurrence: { rule: "3m", repeat: { kind: "interval", n: 3, unit: "month" }, from_completion: false, next: addDays(today, 100) },
    }),
    // Done tasks, shown with the "Done" and "All" toggles (R-3.6.45).
    row("Send the newsletter", { due: addDays(today, -1), status: "done", done: today, done_time: "17:52" }),
    row("Order business cards", { due: addDays(today, 2), status: "cancelled", cancelled: addDays(today, -1) }),
  ].map((r) => ({ ...r, group: "due" as const }));
  return { today: todayRows, inbox: inboxRows, upcoming: upcomingRows };
}

export function demoHistory(): ChangeEntry[] {
  const now = Date.now();
  const at = (minutes: number) => new Date(now - minutes * 60_000).toISOString();
  const entry = (id: string, actor: string, minutes: number, op: ChangeEntry["op"], path: NotePath, undoable = true): ChangeEntry => ({
    id,
    vault: VAULT.id,
    actor,
    at: at(minutes),
    op,
    paths: [path],
    undoable,
    reviewed: true,
  });
  return [
    entry("c-3", "agent:Claude", 4, "modify", PROJECT_PATH),
    entry("c-2", "agent:Claude", 9, "modify", "Landing page.md" as NotePath),
    entry("c-1", "app", 95, "modify", "Inbox.md" as NotePath, false),
    entry("c-0", "external", 240, "create", "daily/2026-11-25.md" as NotePath),
  ];
}

export function demoConflict(): Conflict {
  return {
    id: "k-1",
    vault: VAULT.id,
    path: "Meeting notes.md" as NotePath,
    note_title: "Meeting notes",
    span: { start: 0, end: 10 },
    mine: { text: "- [ ] Send the agenda to the team by Friday", actor: "app", at: new Date(Date.now() - 3_600_000).toISOString() },
    theirs: { text: "- [x] Send the agenda to the team", actor: "device:Phone", at: new Date(Date.now() - 3_000_000).toISOString() },
  };
}

/** The whole demo vault in a fake core. */
export function createDemoCore(options: { readonly conflicts?: boolean } = {}): FakeCore {
  const tasks = demoTasks();
  const note = websiteNote();
  // The note's own query block (`project:website due:next7d`) has no `group:` line.
  const queryRows = tasks.upcoming.filter((r) => r.project?.key === "website").map((r) => ({ ...r, group: null }));
  const core = createFakeCore({
    vaults: [VAULT],
    tasks: {
      today: tasks.today,
      inbox: tasks.inbox,
      upcoming: tasks.upcoming,
      "project:website": [...(tasks.today[0] === undefined ? [] : [{ ...tasks.today[0], group: null }]), ...queryRows],
      "project:website due:next7d is:open\nsort: due\n": queryRows,
    },
    // As the core answers: the built-in views' and the query block's `sort:` lines (vault/templates.rs).
    sorts: { today: ["priority", "due"], upcoming: ["due", "priority"], "project:website due:next7d is:open\nsort: due\n": ["due"] },
    // What the core gives each list's "Add task" row (Today: due today; a project: its key).
    defaults: { today: { due: localDate(new Date()) }, "project:website": { project: "website" } },
    projects: [
      { vault: VAULT.id, key: "website", title: "Website relaunch", path: PROJECT_PATH, open_tasks: 2, status: "active", folder: "projects/Website relaunch", index: PROJECT_PATH },
      // Every project has its index.md: it is what marks the folder (R-3.1.36,
      // docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
      { vault: VAULT.id, key: "garden", title: "Garden", path: "projects/Garden/index.md" as NotePath, open_tasks: 0, status: "active", folder: "projects/Garden", index: "projects/Garden/index.md" as NotePath },
    ],
    // The notes tree (06 "Notes tree"): folders as listFolders answers them.
    folders: [
      folder(VAULT.id, "", ["Inbox", "Landing page", "Meeting notes"], ["daily", "projects", "views", "Work"]),
      folder(VAULT.id, "daily", [["2026-11-25", "Daily 25 Nov"]]),
      folder(VAULT.id, "projects", [], ["projects/Garden", "projects/Website relaunch"]),
      folder(VAULT.id, "projects/Website relaunch", ["Design notes", ["index", "Website relaunch"]], ["projects/Website relaunch/Research"]),
      folder(VAULT.id, "projects/Website relaunch/Research", ["Competitors"]),
      folder(VAULT.id, "views", ["Writing"]),
      folder(VAULT.id, "Work", ["Q1 review"]),
    ],
    notes: { [PROJECT_PATH]: { ...note, hash: "h-0" } },
    noteList: [
      { vault: VAULT.id, path: PROJECT_PATH, title: "Website relaunch" },
      { vault: VAULT.id, path: "Landing page.md" as NotePath, title: "Landing page" },
      { vault: VAULT.id, path: "daily/2026-11-25.md" as NotePath, title: "Daily 25 Nov" },
    ],
    views: [{ vault: VAULT.id, path: "views/Writing.md" as NotePath, title: "Writing" }],
    assignees: ["sam", "mia"],
    backlinks: {
      [PROJECT_PATH]: [
        { vault: VAULT.id, path: "daily/2026-11-25.md" as NotePath, title: "Daily 25 Nov", line: 4, excerpt: "Talked about the Website relaunch with Sam.", task: null },
        { vault: VAULT.id, path: "Inbox.md" as NotePath, title: "Inbox", line: 2, excerpt: "", task: { title: "Ask Sam for the logo files", status: "open" } },
      ],
    },
    links: { [`${VAULT.id}|${PROJECT_PATH}|Landing page`]: { note: "Landing page.md" as NotePath } },
    search: [
      { kind: "notes", vault: VAULT.id, path: "Landing page.md" as NotePath, label: "Landing page", insert: "Landing page" },
      { kind: "notes", vault: VAULT.id, path: PROJECT_PATH, label: "Website relaunch", insert: "Website relaunch" },
      { kind: "headings", vault: VAULT.id, path: PROJECT_PATH, label: "Website relaunch › Tasks", insert: "Website relaunch#Tasks" },
      { kind: "tasks", vault: VAULT.id, path: PROJECT_PATH, label: "Pick a CMS", insert: "@t-1a2b" },
    ],
    history: demoHistory(),
    conflicts: options.conflicts === false ? [] : [demoConflict()],
    sync: { state: "local" },
  });
  for (const r of [...tasks.today, ...tasks.inbox, ...tasks.upcoming]) {
    core.data.details[keyOf(refOf(r))] = detailOf(r, {
      description: r.priority === "high" ? ["Compare three options; agents may add notes here."] : [],
      subtasks: r.priority === "high" ? [task("Ask Sam which CMS the agency knows", { path: r.path, line: r.line + 1 })] : [],
      backlinks: [],
      history: demoHistory().slice(2, 3),
    });
  }
  core.preview = (text, ignored) => {
    const chips = phrases(
      text,
      [
        ["tomorrow 3pm", "due"],
        ["p1", "priority"],
        ["every friday", "every"],
        [">Website", "target"],
        ["@sam", "assign"],
        // `#Name` is a project in capture (R-3.7.15): Garden exists, Errands would be new.
        ["#Garden", "project"],
        ["#Errands", "project"],
      ],
      ignored,
    );
    const project = chips.some((c) => c.field === "project") ? (text.includes("#Garden") ? { name: "Garden", key: "garden", exists: true } : { name: "Errands", key: null, exists: false }) : null;
    return { ...emptyPreview(text, ignored), chips, target: chips.some((c) => c.field === "target") ? "Website relaunch" : null, project };
  };
  core.result = (ops) =>
    okResult({
      next: ops.some((op) => op.kind === "complete" && op.task.line === tasks.today[2]?.line)
        ? task("Weekly review", { due: addDays(localDate(new Date()), 7) })
        : null,
      created: ops.some((op) => op.kind === "promote_to_note") ? PROJECT_PATH : null,
    });
  return core;
}

export const DEMO_VAULT_ID: VaultId = VAULT.id;
