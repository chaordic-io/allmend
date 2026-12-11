// SPDX-License-Identifier: AGPL-3.0-or-later
// A description box's text as the lines the core writes (R-3.6.167, R-3.6.17): a description is
// its non-blank lines (R-3.1.20), so blank ones are left out; the core refuses them.
import type { PreviewPart } from "../../core/types";

/** The lines of `text` the core takes as a description: every line with something on it, as typed. */
export function descriptionLines(text: string): string[] {
  return text.split(/\r\n|\r|\n/u).filter((line) => line.trim() !== "");
}

/** What a row's description line shows (R-3.6.167): its parts' text, links as their text. */
export function descriptionText(parts: readonly PreviewPart[]): string {
  return parts.map((p) => (p.kind === "embed" ? p.name : p.text)).join("");
}
