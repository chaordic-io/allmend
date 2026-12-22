// SPDX-License-Identifier: AGPL-3.0-or-later
// A demo vault for component tests and the screenshot page (test-only). Everything here is the
// structured data the core would return; the note text and its spans come from NoteBuilder.
import type { ActivityEvent, ChangeEntry, Conflict, ContentHash, ContextEntry, NotePath, ProjectStatus, ProjectSummary, Span, SyncConflict, SyncNotice, TaskId, TaskRow, VaultId } from "../core/types";
import { addDays, localDate } from "../shell/tasks/dates";
import { agentOf, createFakeCore, detailOf, emptyPreview, keyOf, okResult, refOf, task, VAULT, withName, type FakeCore } from "./fakeCore";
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

/**
 * A parent with nested subtasks for the Inbox (R-3.6.67), a person and an agent assigned
 * (R-3.2.33): "Plan the team offsite" with 1 of 3 subtasks done, one of them with its own.
 */
export function demoSubtasks(): TaskRow[] {
  const inbox = { path: "Inbox.md" as NotePath, note_title: "Inbox" };
  const parentOf = (r: TaskRow) => ({ line: r.line, id: r.id, title: r.title, status: r.status });
  const offsite = row("Plan the team offsite", { ...inbox, line: 10, assignees: ["sam"], progress: { done: 1, total: 3 } });
  const venue = row("Book the venue", { ...inbox, line: 11, depth: 1, parent: parentOf(offsite), status: "done", done: localDate(new Date()) });
  const agenda = row("Draft the agenda", { ...inbox, line: 12, depth: 1, parent: parentOf(offsite), assignees: ["agent:claude"], progress: { done: 0, total: 1 } });
  const topics = row("Collect topics from the team", { ...inbox, line: 13, depth: 2, parent: parentOf(agenda), assignees: ["agent:claude"] });
  const invites = row("Send the invites", { ...inbox, line: 14, depth: 1, parent: parentOf(offsite) });
  return [offsite, venue, agenda, topics, invites];
}

export function demoHistory(): ChangeEntry[] {
  const now = Date.now();
  const at = (minutes: number) => new Date(now - minutes * 60_000).toISOString();
  const event = (kind: ActivityEvent["kind"], title: string, extra: Partial<ActivityEvent> = {}): ActivityEvent => ({
    kind,
    task: null,
    title,
    value: null,
    blocker: null,
    blocker_title: null,
    asks: false,
    context: [],
    ...extra,
  });
  const entry = (
    id: string,
    actor: string,
    minutes: number,
    op: ChangeEntry["op"],
    path: NotePath,
    undoable = true,
    events: readonly ActivityEvent[] = [],
  ): ChangeEntry => ({
    id,
    vault: VAULT.id,
    actor,
    at: at(minutes),
    op,
    paths: [path],
    undoable,
    reviewed: true,
    overwrote: null,
    events,
  });
  return [
    // What a change did to tasks, worded per locale (R-3.6.89).
    entry("c-3", "agent:Claude", 4, "modify", PROJECT_PATH, true, [
      event("completed", "Pick hosting"),
      event("outcome", "Pick hosting"),
      event("blocker_added", "Publish the page", { blocker: "t-dns1", blocker_title: "Which domain do we launch on?", asks: true }),
      event("due", "Draft copy", { value: "2026-12-04" }),
    ]),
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
    kind: "text",
    span: { start: 0, end: 10 },
    line: 3,
    keep_theirs: true,
    copy: null,
    mine: { text: "- [ ] Send the agenda to the team by Friday", actor: "app", at: new Date(Date.now() - 3_600_000).toISOString() },
    theirs: { text: "- [x] Send the agenda to the team", actor: "device:Phone", at: new Date(Date.now() - 3_000_000).toISOString() },
  };
}

/** R-3.6.142: a Dropbox conflict copy of "Meeting notes", as the core lists it (the shell's `differences` given). */
export function demoSyncCopy(): SyncConflict {
  return {
    vault: VAULT.id,
    path: "Meeting notes.md" as NotePath,
    note_title: "Meeting notes",
    source: { kind: "copy", copy: "Meeting notes (Sam's conflicted copy 2026-12-03).md" as NotePath, tool: "dropbox" },
    this_text: "# Meeting notes\n\n- [ ] Send the agenda\n",
    this_hash: "h-this" as ContentHash,
    other_text: "# Meeting notes\n\n- [ ] Book the room\n",
    other_hash: "h-copy" as ContentHash,
    merged: "# Meeting notes\n\n> [!conflict] conflict copy (Dropbox)\n",
    merge_conflicts: 1,
    differences: [
      { kind: "same", text: "# Meeting notes" },
      { kind: "same", text: "" },
      { kind: "removed", text: "- [ ] Send the agenda" },
      { kind: "added", text: "- [ ] Book the room" },
    ],
  };
}

/** R-3.6.142: git's markers in "Plan", HEAD against `laptop`. */
export function demoSyncMarkers(): SyncConflict {
  return {
    vault: VAULT.id,
    path: "Plan.md" as NotePath,
    note_title: "Plan",
    source: { kind: "markers", ours: "HEAD", theirs: "laptop" },
    this_text: "- [ ] Call Ann\n",
    this_hash: "h-plan" as ContentHash,
    other_text: "- [ ] Call Bob\n",
    other_hash: "h-plan" as ContentHash,
    merged: "- [ ] Call Ann\n- [ ] Call Bob\n",
    merge_conflicts: 0,
    differences: [
      { kind: "removed", text: "- [ ] Call Ann" },
      { kind: "added", text: "- [ ] Call Bob" },
    ],
  };
}

/** R-3.6.141: the notice for the demo vault, nothing to say unless `extra` says it. */
export function demoSyncNotice(extra: Partial<SyncNotice> = {}): SyncNotice {
  return { vault: VAULT.id, tools: [], cannot_exclude: [], dropbox_excluded: false, dropbox_excluded_now: false, stignore_line: null, foreign: null, git_untrack: null, ...extra };
}

/**
 * R-3.6.70: claims in the Inbox: "Draft the agenda" (with the subtasks) taken by agent:claude a few
 * minutes ago, and "Renew passport" taken by sam a day ago and stale.
 */
export function withClaims(rows: readonly TaskRow[]): TaskRow[] {
  const since = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
  return rows.map((r) => {
    if (r.title === "Draft the agenda") return { ...r, status_name: "In progress", hold: { by: ["agent:claude"], instance: "one", since: since(5), stale: false } };
    if (r.title === "Renew passport") return { ...r, assignees: ["sam"], status_name: "In progress", hold: { by: ["sam"], instance: null, since: since(26 * 60), stale: true } };
    return r;
  });
}

/**
 * The decision handoff (R-3.6.71) and an overwrite (R-3.6.72) in the demo vault, for the
 * screenshot page's `?handoff`: Claude asked "Which CMS should we use?" (options as subtasks,
 * Sanity ticked), its own task waiting on it; the waiting task's details show the answer as it
 * reads once the question is done; and the Changes feed shows Claude's write over the person's
 * edit of a few minutes before.
 */
export function withHandoff(core: FakeCore): void {
  const inbox = { path: "Inbox.md" as NotePath, note_title: "Inbox" };
  const question = row("Which CMS should we use?", { ...inbox, line: 40, id: "t-cms0" as TaskId, assignees: ["sam"], blocking: true, progress: { done: 1, total: 3 } });
  const parent = { line: question.line, id: question.id, title: question.title, status: question.status, open: question.status === "open" };
  const options = [
    row("Contentful", { ...inbox, line: 41, depth: 1, parent }),
    row("Sanity", { ...inbox, line: 42, depth: 1, parent, status: "done", done: localDate(new Date()) }),
    row("Other: …", { ...inbox, line: 43, depth: 1, parent }),
  ];
  const linked = { id: question.id, path: question.path, line: question.line, title: question.title, status: question.status, open: question.status === "open" };
  const waiting = row("Set up the CMS", { ...inbox, line: 44, assignees: ["agent:claude"], blocked: true, blocked_by: [{ id: "t-cms0", task: linked }] });
  core.data.tasks["inbox"] = [...(core.data.tasks["inbox"] ?? []), question, ...options, waiting];
  core.data.details[keyOf(refOf(question))] = detailOf(question, {
    description: ["We need one before the agency starts; see [[Website relaunch]]."],
    subtasks: options,
    blocks: [{ id: waiting.id, path: waiting.path, line: waiting.line, title: waiting.title, status: waiting.status, open: waiting.status === "open" }],
  });
  for (const option of options) core.data.details[keyOf(refOf(option))] = detailOf(option);
  core.data.details[keyOf(refOf(waiting))] = detailOf(
    { ...waiting, blocked: false, blocked_by: [{ id: "t-cms0", task: { ...linked, status: "done", open: false } }] },
    {
      answers: [
        {
          id: "t-cms0",
          outcome: "Sanity: the agency knows it; notes in [[CMS comparison]]",
          ticked: [{ line: 42, id: null, title: "Sanity", status: "done" }],
          notes: [{ path: "CMS comparison.md" as NotePath, title: "CMS comparison", text: null }],
        },
      ],
    },
  );
  core.data.search = [...core.data.search, { kind: "notes", vault: VAULT.id, path: "CMS comparison.md" as NotePath, label: "CMS comparison", insert: "CMS comparison" }];
  const at = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
  const base = { vault: VAULT.id, op: "modify" as const, paths: ["Inbox.md" as NotePath], reviewed: true };
  const edited: ChangeEntry = { ...base, id: "c-5", actor: "app", at: at(6), undoable: false, overwrote: null, events: [] };
  const overwriting: ChangeEntry = { ...base, id: "c-6", actor: "agent:Claude", at: at(2), undoable: true, events: [], overwrote: { changes: [{ id: edited.id, actor: edited.actor, at: edited.at }], restored: false } };
  core.data.history = [overwriting, edited, ...core.data.history];
}

/**
 * The Agents page (R-3.6.82) in the demo vault, for the screenshot page's `?agents-page`: Claude
 * is working on one task and waits on you for a decision that holds up another; Codex has a stale
 * claim and a task given to it. Their changes are in the Changes feed, and the Website note was
 * last edited by Claude.
 */
export function withAgents(core: FakeCore): void {
  const since = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
  const inbox = { path: "Inbox.md" as NotePath, note_title: "Inbox" };
  const web = { path: PROJECT_PATH, note_title: "Website relaunch", project: { key: "website", title: "Website relaunch" } };
  const drafting = row("Draft the launch announcement", { ...web, line: 12, assignees: ["agent:claude"], status_name: "In progress", hold: { by: ["agent:claude"], instance: "one", since: since(12), stale: false } });
  const decision = row("Which CMS should we use?", { ...inbox, line: 40, id: "t-cms0" as TaskId, blocking: true });
  const waiting = row("Set up the CMS", { ...web, line: 14, assignees: ["agent:claude"], blocked: true });
  const stale = row("Update the dependencies", { ...web, line: 16, assignees: ["agent:codex"], status_name: "In progress", hold: { by: ["agent:codex"], instance: "two", since: since(5 * 60), stale: true } });
  const given = row("Write release notes", { ...inbox, line: 42, assignees: ["agent:codex"] });
  // The rows where the fake core finds them for ops (Release claim).
  core.data.tasks["agents"] = [drafting, decision, waiting, stale, given];
  core.data.agents = [
    agentOf("claude", {
      label: "Claude",
      color: "orange",
      color_set: true,
      configured: true,
      claim: "unassigned",
      presence: { last_seen: since(2), client: "claude-code", read_only: false, mount: null },
      last_change: since(4),
      working: [drafting],
      waiting: [{ decision, waiting: [waiting] }],
    }),
    agentOf("codex", { color: "indigo", presence: { last_seen: since(6 * 60), client: "codex-mcp-client", read_only: false, mount: "9p" }, last_change: since(5 * 60), stale: [stale], assigned: [given] }),
  ];
  const at = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
  const base = { vault: VAULT.id, reviewed: true, undoable: true, overwrote: null, events: [] };
  core.data.history = [
    { ...base, id: "c-a3", actor: "agent:claude", at: at(4), op: "modify", paths: [PROJECT_PATH] },
    { ...base, id: "c-a2", actor: "agent:claude", at: at(7), op: "create", paths: ["Launch announcement.md" as NotePath] },
    { ...base, id: "c-a1", actor: "agent:claude", at: at(12), op: "modify", paths: [PROJECT_PATH] },
    { ...base, id: "c-b1", actor: "agent:codex", at: at(5 * 60), op: "modify", paths: [PROJECT_PATH] },
    ...core.data.history,
  ];
  // What they did by day (R-3.10.37): the 7 local days ending today, oldest first.
  const day = (back: number) => {
    const d = new Date(Date.now() - back * 86_400_000);
    return `${String(d.getFullYear())}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  };
  const week = (rows: readonly [number, number, number, number][]) =>
    rows.map(([completed, created, edited, asked], i) => ({ day: day(6 - i), completed, created, edited, asked }));
  core.data.activity = [
    {
      vault: VAULT.id,
      name: "claude",
      days: week([[1, 2, 3, 0], [0, 0, 0, 0], [3, 1, 4, 0], [2, 0, 2, 1], [0, 1, 1, 0], [5, 2, 6, 0], [4, 1, 6, 1]]),
      week: { completed: 9, created: 4, edited: 13, asked: 2 },
    },
    { vault: VAULT.id, name: "codex", days: week([[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [1, 0, 1, 0], [0, 0, 0, 0]]), week: { completed: 1, created: 0, edited: 1, asked: 0 } },
  ];
  // What Claude read through Allmend for the announcement (R-3.10.36).
  core.data.reads = [
    {
      vault: VAULT.id,
      actor: "agent:claude",
      task: "t-anno",
      task_title: "Draft the launch announcement",
      day: day(0),
      reads: [
        { time: at(9), kind: "context", path: null, id: "t-anno" },
        { time: at(8), kind: "note", path: "Brand voice.md", id: null },
        { time: at(8), kind: "note", path: PROJECT_PATH, id: null },
      ],
    },
  ];
}

/**
 * A context pack for Today's first task, "Pick a CMS" (R-3.10.34, R-3.6.85): the task as text, a
 * note attached in the app with the words after its link, a note the person wrote for the agent,
 * and found links: a linked note, the project's overview and two related notes.
 */
export function withContextPack(core: FakeCore): void {
  const first = core.data.tasks["today"]?.[0];
  if (first === undefined) return;
  const entry = (title: string, extra: Partial<ContextEntry>): ContextEntry => withName({
    kind: "note",
    path: `${title}.md` as NotePath,
    line: null,
    id: null,
    heading: null,
    title,
    reason: { kind: "linked" },
    tier: "linked",
    text: "",
    ...extra,
  });
  const note = "Keep the hosting we have; the agency prefers a headless CMS.";
  const items: ContextEntry[] = [
    entry(first.title.replace(/ #\w+$/u, ""), {
      kind: "task",
      path: first.path,
      line: first.line,
      id: first.id,
      reason: { kind: "task" },
      tier: "task",
      text: "- [ ] Pick a CMS #web @due(…) @p(high)\n  Compare three options; agents may add notes here.\n  Context:\n    - [[Budget 2027]] — the numbers we agreed on\n    - Keep the hosting we have; the agency prefers a headless CMS.\n  - [ ] Ask Sam which CMS the agency knows",
    }),
    entry("Budget 2027", { reason: { kind: "attached", by: "app" }, tier: "attached", text: "the numbers we agreed on" }),
    entry(note, { kind: "text", path: first.path, line: first.line + 4, reason: { kind: "attached", by: "app" }, tier: "attached", text: note }),
    entry("Landing page", {}),
    entry("Website relaunch", { path: PROJECT_PATH, reason: { kind: "projectOverview", project: "Website relaunch" }, tier: "project" }),
    entry("CMS comparison", { path: "Work/CMS comparison.md" as NotePath, reason: { kind: "matches", words: ["CMS"] }, tier: "related" }),
    entry("Meeting notes", { reason: { kind: "matches", words: ["CMS", "pick"] }, tier: "related" }),
  ];
  core.data.contexts[keyOf(refOf(first))] = { task: { id: first.id, path: first.path, line: first.line, title: first.title }, items };
}

/** The whole demo vault in a fake core. */
export function createDemoCore(
  options: {
    readonly conflicts?: boolean;
    /** The Inbox holds a parent with nested subtasks (R-3.6.67). */
    readonly subtasks?: boolean;
    /** Two Inbox tasks are held, one of them stale (R-3.6.70, `withClaims`). */
    readonly claims?: boolean;
  } = {},
): FakeCore {
  const base = demoTasks();
  const nested = options.subtasks === true ? { ...base, inbox: [...base.inbox, ...demoSubtasks()] } : base;
  const tasks = options.claims === true ? { ...nested, inbox: withClaims(nested.inbox) } : nested;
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
    assignees: options.subtasks === true ? ["agent:claude", "mia", "sam"] : ["sam", "mia"],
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

/** A project in the demo vault, in its own folder under `projects/` (R-3.1.36). */
export const project = (key: string, title: string, status: ProjectStatus, open = 0): ProjectSummary => ({
  vault: VAULT.id,
  key,
  title,
  path: `projects/${title}/index.md` as NotePath,
  open_tasks: open,
  status,
  folder: `projects/${title}`,
  index: `projects/${title}/index.md` as NotePath,
});

/**
 * The demo vault with a paused, a done and an archived project beside Website relaunch and
 * Garden (R-3.6.60), each with its folder in the notes tree; `titles` names them.
 */
export function withClosed(core: FakeCore, titles: { readonly kitchen: string; readonly trip: string; readonly birthday: string } = { kitchen: "Kitchen", trip: "Trip", birthday: "Birthday" }): void {
  core.data.projects = [...core.data.projects, project("kitchen", titles.kitchen, "paused", 1), project("trip", titles.trip, "done", 0), project("birthday", titles.birthday, "archived", 3)];
  const closed = [titles.birthday, "Garden", titles.kitchen, titles.trip].map((t) => `projects/${t}`);
  core.data.folders = [
    ...core.data.folders.filter((f) => f.path !== "projects"),
    folder(VAULT.id, "projects", [], [...closed, "projects/Website relaunch"].sort()),
    folder(VAULT.id, `projects/${titles.birthday}`, [["index", titles.birthday], "Guests"]),
    folder(VAULT.id, "projects/Garden", [["index", "Garden"]]),
    folder(VAULT.id, `projects/${titles.kitchen}`, [["index", titles.kitchen]]),
    folder(VAULT.id, `projects/${titles.trip}`, [["index", titles.trip]]),
  ];
}
