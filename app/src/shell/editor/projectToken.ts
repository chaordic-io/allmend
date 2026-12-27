// SPDX-License-Identifier: AGPL-3.0-or-later
// A `@project(key)` typed in a note that names no project (docs/proposals/open-vaults-and-unknown-projects.md §Q6):
// when the cursor leaves its line the editor asks "Create project “key”?". The core's parse says
// which line holds which task and its tokens; nothing here reads markdown.
import type { ParsedNote, ProjectSummary } from "../../core/types";

/**
 * The value of the first `@project(…)` token of the task on `line` (1-based) that names none of
 * `projects` by key, compared exactly as the core compares keys (R-3.1.37: case-sensitive; review
 * app-ui-editor#1), or null: no task there, no such token, or every one names a project.
 */
export function unknownProjectToken(parsed: ParsedNote, line: number, projects: readonly Pick<ProjectSummary, "key">[]): string | null {
  const task = parsed.tasks.find((t) => t.location.line === line);
  if (task === undefined) return null;
  const keys = new Set(projects.map((p) => p.key));
  const unknown = task.tokens.find((t) => t.key === "project" && (t.value ?? "").trim() !== "" && !keys.has((t.value ?? "").trim()));
  return unknown === undefined ? null : (unknown.value ?? "").trim();
}

