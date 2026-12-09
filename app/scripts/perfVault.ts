// SPDX-License-Identifier: AGPL-3.0-or-later
// A large, deterministic vault for the rendering performance pass (step 12k): the timing harness
// (src/test/e2e/perf.e2e.ts) opens it in the release builds, and anyone can open it by hand to
// feel the app at scale. The same seed gives the same files, byte for byte.
//
// Default shape: ~2,000 notes in deep folders with long names, ~5,000 tasks across 12 projects
// (dates around today, tags, priorities, statuses, assignees, subtasks, descriptions), a few
// 2,000-line notes (headings, paragraphs, tables, task lines, links), [[links]] between notes,
// members, and saved views.
//
// Several large vaults at once (the owner, 2026-12-09: lag with several large vaults open):
// `generateMultiVault` / `--vaults N` writes N vaults side by side, each from its own seed, with
// task ids distinct across all of them, and a few text PDFs each (the PDF scanner's work).
//
// Run (from app/): node scripts/perfVault.ts <folder> [--notes 2000] [--tasks 5000] [--long 3] [--seed 1] [--today YYYY-MM-DD]
//   Several: node scripts/perfVault.ts <folder> --vaults 5 [--notes 1500] [--tasks 3000] [--pdfs 8] …
//   (each vault in <folder>/<name>, MULTI_VAULT_NAMES).
// The folder must not exist or be empty.

import { existsSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

export interface PerfVaultOptions {
  readonly notes: number;
  readonly tasks: number;
  /** How many 2,000-line notes. */
  readonly longNotes: number;
  readonly seed: number;
  /** The day dates are spread around (YYYY-MM-DD). */
  readonly today: string;
  /**
   * Where this vault's task ids start counting (default 0): vaults opened together get distinct
   * ranges, so no `@id` is in two of them.
   */
  readonly idBase?: number;
}

export const DEFAULT_OPTIONS: PerfVaultOptions = { notes: 2000, tasks: 5000, longNotes: 3, seed: 1, today: "2026-12-04" };

/** Mulberry32: small, seeded, good enough for test data. */
function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const WORDS = (
  "quarterly planning review northern region supplier onboarding retrospective budget forecast hiring " +
  "roadmap migration customer research interview workshop architecture decision record incident analysis " +
  "launch checklist partnership proposal marketing campaign content calendar security audit compliance " +
  "training material release notes infrastructure capacity offsite agenda board meeting design system " +
  "accessibility localisation pricing experiment analytics dashboard vendor contract renewal handbook"
).split(" ");
const TAGS = ["writing", "web", "ops", "finance", "hiring", "legal", "design", "research", "urgent", "someday"];
const PEOPLE = ["sam", "lee-chen", "mia", "noah", "aisha", "jonas", "elena", "agent:claude"];
const STATUSES = ["In progress", "Blocked", "Waiting"];
const PRIORITIES = ["high", "medium", "low"];
const PROJECTS = [
  "Website relaunch and content migration programme",
  "Customer research interviews for the northern region",
  "Supplier onboarding and contract renewal process",
  "Security audit and compliance remediation",
  "Hiring plan for the platform engineering team",
  "Quarterly board meeting preparation",
  "Design system accessibility overhaul",
  "Pricing experiment and analytics dashboard",
  "Infrastructure capacity planning 2027",
  "Localisation of the help centre into twelve languages",
  "Partnership proposal with the regional distributors",
  "Annual offsite agenda and logistics",
];

/** The vault's files: path (with `/`) to text. */
export function generatePerfVault(options: PerfVaultOptions = DEFAULT_OPTIONS): Map<string, string> {
  const random = rng(options.seed);
  const pick = <T>(list: readonly T[]): T => list[Math.floor(random() * list.length)] as T;
  const chance = (p: number) => random() < p;
  const phrase = (n: number) => Array.from({ length: n }, () => pick(WORDS)).join(" ");
  const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
  const base = Date.parse(`${options.today}T00:00:00Z`);
  const day = (offset: number) => new Date(base + offset * 86_400_000).toISOString().slice(0, 10);
  let idCounter = options.idBase ?? 0;
  const ALPHABET = "abcdefghijklmnopqrstuvwxyz234567";
  const taskId = () => {
    let n = idCounter++;
    let s = "";
    for (let i = 0; i < 6; i++) {
      s += ALPHABET.charAt(n % 32);
      n = Math.floor(n / 32);
    }
    return `t-${s}`;
  };

  const files = new Map<string, string>();

  // Folders: each project gets a deep chain of sub-folders with long names; an Areas tree beside.
  const folders: { path: string; project: number | null }[] = [];
  PROJECTS.forEach((name, index) => {
    const root = `Projects/${name}`;
    folders.push({ path: root, project: index });
    let parent = root;
    const depth = 2 + (index % 4);
    for (let level = 0; level < depth; level++) {
      parent = `${parent}/${capital(phrase(3))} ${String(level + 1)}`;
      folders.push({ path: parent, project: index });
    }
  });
  for (let area = 0; area < 8; area++) {
    let parent = `Areas/${capital(phrase(2))} area ${String(area + 1)}`;
    folders.push({ path: parent, project: null });
    for (let level = 0; level < 5; level++) {
      parent = `${parent}/${capital(phrase(4))} ${String(level + 1)}`;
      folders.push({ path: parent, project: null });
    }
  }

  // Note titles first, so links can point at any of them.
  const titles: string[] = [];
  const notePaths: string[] = [];
  const projectCount = PROJECTS.length;
  const plainNotes = Math.max(0, options.notes - projectCount - options.longNotes);
  for (let i = 0; i < plainNotes; i++) {
    const title = `${capital(phrase(4 + (i % 5)))} ${String(i + 1)}`;
    titles.push(title);
    notePaths.push(`${pick(folders).path}/${title}.md`);
  }
  const longTitles = Array.from({ length: options.longNotes }, (_, i) => `Long reference document ${String(i + 1)}`);
  titles.push(...longTitles);

  const link = () => `[[${pick(titles)}]]`;

  const taskLine = (indent: string, withChildren: boolean): string[] => {
    const done = chance(0.2);
    const cancelled = !done && chance(0.03);
    const parts = [`${indent}- [${done ? "x" : cancelled ? "-" : " "}] ${capital(phrase(3 + Math.floor(random() * 6)))}`];
    if (chance(0.15)) parts.push(link());
    if (chance(0.4)) parts.push(`#${pick(TAGS)}`);
    if (chance(0.2)) parts.push(`#${pick(TAGS)}`);
    if (!done && !cancelled && chance(0.12)) parts.push(`@status(${pick(STATUSES)})`);
    if (chance(0.08)) parts.push(`@start(${day(Math.floor(random() * 30) - 5)})`);
    if (chance(0.6)) parts.push(`@due(${day(Math.floor(random() * 120) - 40)})`);
    if (chance(0.45)) parts.push(`@p(${pick(PRIORITIES)})`);
    if (chance(0.15)) parts.push(`@est(${String(1 + Math.floor(random() * 8))}h)`);
    if (chance(0.5)) parts.push(`@assign(${pick(PEOPLE)})`);
    if (done) parts.push(`@done(${day(-Math.floor(random() * 60))})`);
    if (cancelled) parts.push(`@cancelled(${day(-Math.floor(random() * 60))})`);
    if (chance(0.7)) parts.push(`@id(${taskId()})`);
    const lines = [parts.join(" ")];
    if (chance(0.15)) lines.push(`${indent}  ${capital(phrase(10))}, see ${link()}.`);
    if (withChildren && chance(0.18)) {
      const n = 1 + Math.floor(random() * 4);
      for (let c = 0; c < n; c++) lines.push(...taskLine(`${indent}  `, false));
    }
    return lines;
  };
  const countTasks = (lines: readonly string[]) => lines.filter((l) => /^\s*- \[[ xX-]\]/.test(l)).length;

  // Tasks are dealt out: half to the projects' index notes, half to the plain notes.
  let tasksLeft = options.tasks;
  const projectTasks: string[][] = PROJECTS.map(() => []);
  const noteTasks: string[][] = notePaths.map(() => []);
  while (tasksLeft > 0) {
    const lines = taskLine("", true);
    const target = chance(0.5) ? pick(projectTasks) : noteTasks.length > 0 ? pick(noteTasks) : pick(projectTasks);
    target.push(...lines);
    tasksLeft -= countTasks(lines);
  }

  PROJECTS.forEach((name, index) => {
    const key = name.split(" ")[0]?.toLowerCase().replace(/[^a-z0-9]/g, "") ?? "p";
    const body = [
      "---",
      "type: project",
      `key: ${key}${String(index)}`,
      `status: ${index === projectCount - 1 ? "paused" : "active"}`,
      "---",
      `# ${name}`,
      "",
      `${capital(phrase(20))}. See ${link()} and ${link()}.`,
      "",
      "## Tasks",
      "",
      ...(projectTasks[index] ?? []),
      "",
    ];
    files.set(`Projects/${name}/index.md`, body.join("\n"));
  });

  notePaths.forEach((path, i) => {
    const title = titles[i] ?? "";
    const lines = [`# ${title}`, ""];
    const paragraphs = 1 + Math.floor(random() * 4);
    for (let p = 0; p < paragraphs; p++) {
      lines.push(`${capital(phrase(25 + Math.floor(random() * 40)))}. Related: ${link()}, ${link()}.`, "");
    }
    const tasks = noteTasks[i] ?? [];
    if (tasks.length > 0) lines.push("## Actions", "", ...tasks, "");
    files.set(path, lines.join("\n"));
  });

  longTitles.forEach((title) => {
    const lines = [`# ${title}`, ""];
    let section = 0;
    while (lines.length < 2000) {
      section++;
      lines.push(`## ${capital(phrase(4))} ${String(section)}`, "");
      for (let p = 0; p < 3; p++) lines.push(`${capital(phrase(40))} ${link()} ${phrase(20)}.`, "");
      if (section % 4 === 0) {
        lines.push("| Item | Owner | Due | Notes |", "| --- | --- | --- | --- |");
        for (let r = 0; r < 8; r++) lines.push(`| ${capital(phrase(2))} | ${pick(PEOPLE)} | ${day(r)} | ${phrase(6)} |`);
        lines.push("");
      }
      if (section % 3 === 0) {
        for (let t = 0; t < 4; t++) lines.push(`- [ ] ${capital(phrase(5))} @due(${day(t * 3)}) #${pick(TAGS)}`);
        lines.push("");
      }
      if (section % 5 === 0) lines.push("- " + phrase(8), "- " + phrase(8), "  - " + phrase(6), "");
    }
    files.set(`Reference/Long documents/${title}.md`, lines.slice(0, 2000).join("\n") + "\n");
  });

  // Tables and note embeds (the editor's widgets), and a few notes a sync left conflict callouts in.
  const embeds = ["# Tables and embeds", ""];
  for (let k = 0; k < 6; k++) {
    embeds.push(`## Table ${String(k + 1)}`, "", "| Item | Owner | Due | Notes |", "| --- | --- | --- | --- |");
    for (let r = 0; r < 12; r++) embeds.push(`| ${capital(phrase(2))} | ${pick(PEOPLE)} | ${day(r)} | ${phrase(5)} ${link()} |`);
    embeds.push("", `![[${titles[k] ?? ""}]]`, "");
  }
  files.set("Reference/Tables and embeds.md", embeds.join("\n"));
  for (let c = 0; c < 5; c++) {
    files.set(
      `Reference/Conflicted note ${String(c + 1)}.md`,
      [`# Conflicted note ${String(c + 1)}`, "", `- [ ] ${capital(phrase(5))}`, "", "> [!conflict] Remote version — Sam's phone, 2026-11-25 14:02", `> - [x] ${capital(phrase(5))}`, ""].join("\n"),
    );
  }

  files.set("Inbox.md", ["# Inbox", "", "- [ ] Buy a birthday present for Mia", `- [ ] Renew passport @due(${day(40)})`, ""].join("\n"));
  files.set("views/By project.md", "# By project\n\n```query\nis:open\nsort: due, p\ngroup: project\n```\n");
  files.set("views/Writing.md", "# Writing\n\n```query\n#writing is:open\nsort: due\n```\n");
  files.set("views/Sam's week.md", "# Sam's week\n\n```query\nis:open assign:sam due:<+7d\nsort: due\ngroup: project\n```\n");
  files.set(
    ".allmend/members.json",
    JSON.stringify(
      {
        version: 1,
        members: PEOPLE.filter((p) => !p.startsWith("agent:")).map((handle) => ({ handle, name: capital(handle.replace("-", " ")), kind: "person" })),
      },
      null,
      2,
    ) + "\n",
  );
  return files;
}

function writeFiles(folder: string, files: ReadonlyMap<string, string | Uint8Array>): void {
  for (const [path, content] of files) {
    const full = join(folder, ...path.split("/"));
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, content);
  }
}

function ensureEmpty(folder: string): void {
  if (existsSync(folder) && readdirSync(folder).length > 0) throw new Error(`${folder} is not empty`);
}

/** Writes the vault into `folder` (created; must be empty). */
export function writePerfVault(folder: string, options: PerfVaultOptions = DEFAULT_OPTIONS): number {
  ensureEmpty(folder);
  const files = generatePerfVault(options);
  writeFiles(folder, files);
  return files.size;
}

export interface MultiVaultOptions {
  readonly vaults: number;
  /** Each vault's notes, tasks and long notes. */
  readonly notes: number;
  readonly tasks: number;
  readonly longNotes: number;
  /** Text PDFs per vault (a few pages each), in `Documents/`. */
  readonly pdfs: number;
  /** The first vault's seed; vault i takes `seed + i`. */
  readonly seed: number;
  readonly today: string;
}

export const DEFAULT_MULTI_OPTIONS: MultiVaultOptions = { vaults: 5, notes: 1500, tasks: 3000, longNotes: 1, pdfs: 8, seed: 11, today: DEFAULT_OPTIONS.today };

/** The vaults' folder names, in order (more than these: `Vault 6`, `Vault 7`, …). */
export const MULTI_VAULT_NAMES = ["Work", "Personal", "Clients", "Research", "Team wiki"];

/** How far apart the vaults' task-id ranges start: more ids than any one vault uses. */
const ID_STRIDE = 1 << 20;

export interface GeneratedVault {
  /** The vault's folder name. */
  readonly name: string;
  /** Path (with `/`) to text or, for a PDF, bytes. */
  readonly files: ReadonlyMap<string, string | Uint8Array>;
}

/** Makes a PDF with one page per line of text (app/src/test/fixtures/pdfs.ts `textPdf`). */
export type TextPdf = (lines: readonly string[]) => Uint8Array;

/**
 * N large vaults opened together: each its own seed, task ids distinct across all, and
 * `options.pdfs` PDFs each when given `pdf` to make them (without it, none: this file is also
 * compiled with the app's tests, which can't import a script's `.ts` module by name).
 */
export function generateMultiVault(options: MultiVaultOptions = DEFAULT_MULTI_OPTIONS, pdf?: TextPdf): GeneratedVault[] {
  return Array.from({ length: options.vaults }, (_, i) => {
    const name = MULTI_VAULT_NAMES[i] ?? `Vault ${String(i + 1)}`;
    const files = new Map<string, string | Uint8Array>(
      generatePerfVault({ notes: options.notes, tasks: options.tasks, longNotes: options.longNotes, seed: options.seed + i, today: options.today, idBase: i * ID_STRIDE }),
    );
    for (let p = 0; pdf !== undefined && p < options.pdfs; p++) {
      const lines = Array.from({ length: 3 + (p % 4) }, (_, page) => `${name} document ${String(p + 1)}, page ${String(page + 1)}: quarterly supplier contract terms and the renewal schedule`);
      files.set(`Documents/${name} document ${String(p + 1)}.pdf`, pdf(lines));
    }
    return { name, files };
  });
}

/** Writes the vaults into `folder` (created; must be empty), each in `folder/<name>`; returns their folders. */
export function writeMultiVault(folder: string, options: MultiVaultOptions = DEFAULT_MULTI_OPTIONS, pdf?: TextPdf): string[] {
  ensureEmpty(folder);
  return generateMultiVault(options, pdf).map(({ name, files }) => {
    const root = join(folder, name);
    writeFiles(root, files);
    return root;
  });
}

/** The command line's folder and options: one vault, or with `--vaults N` several. */
export function parseArgs(argv: readonly string[]): { folder: string; options: PerfVaultOptions } | { folder: string; multi: MultiVaultOptions } {
  const [folder, ...rest] = argv;
  if (folder === undefined)
    throw new Error("usage: node scripts/perfVault.ts <folder> [--vaults N] [--notes N] [--tasks N] [--long N] [--pdfs N] [--seed N] [--today YYYY-MM-DD]");
  const given = new Map<string, string>();
  for (let i = 0; i < rest.length; i += 2) {
    const flag = rest[i] ?? "";
    if (!["--vaults", "--notes", "--tasks", "--long", "--pdfs", "--seed", "--today"].includes(flag)) throw new Error(`unknown option ${flag}`);
    given.set(flag, rest[i + 1] ?? "");
  }
  const number = (flag: string, fallback: number) => (given.has(flag) ? Number(given.get(flag)) : fallback);
  if (given.has("--vaults")) {
    const d = DEFAULT_MULTI_OPTIONS;
    return {
      folder,
      multi: {
        vaults: number("--vaults", d.vaults),
        notes: number("--notes", d.notes),
        tasks: number("--tasks", d.tasks),
        longNotes: number("--long", d.longNotes),
        pdfs: number("--pdfs", d.pdfs),
        seed: number("--seed", d.seed),
        today: given.get("--today") ?? d.today,
      },
    };
  }
  if (given.has("--pdfs")) throw new Error("--pdfs is for several vaults (--vaults N)");
  const d = DEFAULT_OPTIONS;
  return {
    folder,
    options: { notes: number("--notes", d.notes), tasks: number("--tasks", d.tasks), longNotes: number("--long", d.longNotes), seed: number("--seed", d.seed), today: given.get("--today") ?? d.today },
  };
}

if (import.meta.url === `file://${process.argv[1] ?? ""}`) {
  const parsed = parseArgs(process.argv.slice(2));
  if ("multi" in parsed) {
    // By a name held in a variable: Node needs the module's own file name, the app's tests'
    // compiler refuses one written out.
    const fixtures = "../src/test/fixtures/pdfs.ts";
    const { textPdf } = (await import(fixtures)) as { textPdf: TextPdf };
    const roots = writeMultiVault(parsed.folder, parsed.multi, textPdf);
    process.stdout.write(`wrote ${String(roots.length)} vaults to ${parsed.folder}\n`);
  } else {
    const count = writePerfVault(parsed.folder, parsed.options);
    process.stdout.write(`wrote ${String(count)} files to ${parsed.folder}\n`);
  }
}
