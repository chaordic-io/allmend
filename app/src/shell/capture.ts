// SPDX-License-Identifier: AGPL-3.0-or-later
// Quick-capture helpers that only track positions in what the user typed; the core does all the
// parsing (SPEC 3.7).
import { OffsetMap } from "../core/spans";
import type { Span } from "../core/types";
import { foldText, matchesWords } from "./commands";
import { minimalChange } from "./editor/merge";

/**
 * Keeps the chips the user turned back into text pointing at the same words after an edit: a
 * span the edit touched is dropped, one after it moves with it. Spans are UTF-8 bytes.
 */
export function shiftIgnored(before: string, after: string, ignored: readonly Span[]): Span[] {
  const change = minimalChange(before, after);
  if (change === null) return [...ignored];
  const oldMap = new OffsetMap(before);
  const newMap = new OffsetMap(after);
  const delta = change.insert.length - (change.to - change.from);
  const out: Span[] = [];
  for (const span of ignored) {
    const { from, to } = oldMap.range(span);
    if (to <= change.from) out.push({ start: newMap.toByte(from), end: newMap.toByte(to) });
    else if (from >= change.to) out.push({ start: newMap.toByte(from + delta), end: newMap.toByte(to + delta) });
  }
  return out;
}

/** What a picker picks: a note or project (`>`), an assignee (`@`) or a project (`#`, R-3.7.15). */
export type PickerKind = "target" | "assign" | "project";

const SIGILS: Readonly<Record<string, PickerKind>> = { ">": "target", "@": "assign", "#": "project" };
/** The sigil each picker writes before the chosen name. */
export const SIGIL_OF: Readonly<Record<PickerKind, ">" | "@" | "#">> = { target: ">", assign: "@", project: "#" };

/**
 * The `>target`, `@assignee` or `#project` word being typed at the caret, if any (06 "Quick
 * capture"). A sigil escaped with `\` (`\#x`, which stays text) opens no picker.
 */
export function pickerAt(text: string, caret: number): { kind: PickerKind; query: string; from: number } | null {
  const before = text.slice(0, caret);
  const match = /(^|\s)([>@#])("?[^\s"]*)$/.exec(before);
  if (match === null) return null;
  const kind = SIGILS[match[2] ?? ""];
  if (kind === undefined) return null;
  const word = match[3] ?? "";
  return { kind, query: word.replace(/^"/, ""), from: caret - word.length - 1 };
}

/** Replaces the picker word with the chosen name, quoted when it has spaces. */
export function insertPick(text: string, caret: number, from: number, sigil: ">" | "@" | "#", name: string): { text: string; caret: number } {
  const value = /\s/.test(name) ? `${sigil}"${name}"` : `${sigil}${name}`;
  const next = `${text.slice(0, from)}${value} ${text.slice(caret).replace(/^\s+/, "")}`;
  return { text: next, caret: from + value.length + 1 };
}


/**
 * The projects the `#` picker offers for what is typed: every word of it in the title, folder
 * name or key, ignoring case and accents; names that start with it first, then the others, each
 * in the order given (06 "Add task": close existing names first, so a typo shows before it makes
 * a project).
 */
export function rankProjects<P extends { readonly title: string; readonly key: string; readonly folder?: string }>(projects: readonly P[], query: string, locale: string): P[] {
  // Case and accents folded as the core matches project names (R-3.7.15).
  const names = (p: P) => [p.title, p.key, p.folder?.split("/").at(-1) ?? ""];
  const matching = projects.filter((p) => matchesWords(names(p).join(" "), query, locale));
  const head = foldText(query, locale).trim();
  const starts = (p: P) => head !== "" && names(p).some((n) => foldText(n, locale).startsWith(head));
  return [...matching.filter(starts), ...matching.filter((p) => !starts(p))];
}
