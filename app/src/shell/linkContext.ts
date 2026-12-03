// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * The `[[` being typed before the cursor (R-3.6.21): what to search, whether it is a task
 * (`[[@`), and where the target starts. The note editor's autocomplete and the Outcome field
 * (R-3.6.71) both offer links from it.
 */
export function linkContext(before: string): { query: string; tasks: boolean; offset: number } | null {
  const open = before.lastIndexOf("[[");
  if (open === -1) return null;
  const typed = before.slice(open + 2);
  if (/[\]\n]/.test(typed)) return null;
  const tasks = typed.startsWith("@");
  return { query: tasks ? typed.slice(1) : typed, tasks, offset: open + 2 };
}
