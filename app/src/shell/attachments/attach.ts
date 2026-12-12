// SPDX-License-Identifier: AGPL-3.0-or-later
// Adding files to a note (R-3.6.38): pasted, dropped or picked with "Attach file…". Each file is
// checked against the size limit before the core sees it, named (a pasted screenshot gets a dated
// name), copied into the vault by the core, and its link comes back to be inserted at the cursor.
import type { Text } from "@codemirror/state";
import type { CoreApi } from "../../core/api";
import { toCoreError, type CoreError } from "../../core/errors";
import type { AddedAttachment, NotePath, VaultId } from "../../core/types";
import { extensionForType, fileNameOf, MAX_ATTACHMENT_BYTES, needsPastedName } from "./files";

/** The command palette's "Attach file…" asks the open note's editor through this event. */
export const ATTACH_EVENT = "vault:attach-file";

export function requestAttach(): void {
  window.dispatchEvent(new Event(ATTACH_EVENT));
}

export function onAttachRequest(listener: () => void): () => void {
  window.addEventListener(ATTACH_EVENT, listener);
  return () => {
    window.removeEventListener(ATTACH_EVENT, listener);
  };
}

/** What a file is added as. */
export interface NamedFile {
  readonly file: Blob;
  readonly name: string;
}

/**
 * Names the files and sets aside those over the limit (refused before any call, R-3.6.38).
 * `pastedName` gives a pasted image's name without its extension.
 */
export function prepareFiles(
  files: readonly File[],
  pasted: boolean,
  pastedName: () => string,
): { readonly accepted: readonly NamedFile[]; readonly tooLarge: readonly File[] } {
  const accepted: NamedFile[] = [];
  const tooLarge: File[] = [];
  for (const file of files) {
    if (file.size > MAX_ATTACHMENT_BYTES) {
      tooLarge.push(file);
      continue;
    }
    const name = pasted && needsPastedName(file) ? `${pastedName()}.${extensionForType(file.type)}` : file.name;
    accepted.push({ file, name });
  }
  return { accepted, tooLarge };
}

/** What the files given to the core came to: the links, names and failures {@link addEach} reports. */
export interface AddedFiles {
  readonly links: readonly string[];
  /** The names the added files got in the vault (made portable by the core). */
  readonly added: readonly string[];
  readonly failed: readonly { readonly name: string; readonly error: CoreError }[];
}

/**
 * Adds each file through `add` (the core's `addAttachment` for a note, R-3.6.38, or `addFile` for
 * a folder, R-3.6.64), in order: the links to insert, the names the added files got in the vault,
 * and what failed and why.
 */
export async function addEach(
  files: readonly NamedFile[],
  add: (name: string, bytes: Uint8Array) => Promise<AddedAttachment>,
): Promise<AddedFiles> {
  const links: string[] = [];
  const added: string[] = [];
  const failed: { name: string; error: CoreError }[] = [];
  for (const { file, name } of files) {
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const result = await add(name, bytes);
      links.push(result.link);
      added.push(fileNameOf(result.path));
    } catch (raw: unknown) {
      failed.push({ name, error: toCoreError(raw) });
    }
  }
  return { links, added, failed };
}

/** Adds each file to `note`'s attachments through the core ({@link addEach}). */
export function addFiles(core: CoreApi, vault: VaultId, note: NotePath, files: readonly NamedFile[]): Promise<AddedFiles> {
  return addEach(files, (name, bytes) => core.addAttachment(vault, note, name, bytes));
}

/** Why the core refused a file, as the editor and the tree say it (R-3.6.38, R-3.6.64). */
export type Refusal = "tooLarge" | "isNote" | "failed";

/**
 * The refusal `error` is for the file `name`: `invalid` with field `bytes` is too large; with
 * field `file_name` it is a note's name, unless the name starts with a dot (R-3.10.26 refuses a
 * hidden name with the same field), which is said as any other failure.
 */
export function refusalOf(error: CoreError, name: string): Refusal {
  if (error.code !== "invalid") return "failed";
  if (error.field === "bytes") return "tooLarge";
  if (error.field !== "file_name") return "failed";
  const trimmed = name.trim();
  return trimmed.startsWith(".") && !/\.md$/i.test(trimmed) ? "failed" : "isNote";
}

/**
 * What to say for the file `name` the core refused with `error` (R-3.6.38): too large (with the
 * `limit` as said), a note's name, or the reason in words (`reason`, from the error's code).
 */
export function refusalText(
  t: (key: "attach.tooLarge" | "attach.isNote" | "attach.failed", values: Record<string, string>) => string,
  name: string,
  error: CoreError,
  limit: string,
  reason: string,
): string {
  const refusal = refusalOf(error, name);
  if (refusal === "tooLarge") return t("attach.tooLarge", { name, limit });
  if (refusal === "isNote") return t("attach.isNote", { name });
  return t("attach.failed", { name, reason });
}

/** Where added files' links go in the note's text, and where the cursor goes after them. */
export interface LinkInsertion {
  readonly from: number;
  readonly insert: string;
  /** The cursor after the insertion: on the line after the last link. */
  readonly cursor: number;
}

/**
 * Puts the links in at the cursor, each on a line of its own (R-3.6.38): on the cursor's line
 * when it is blank, else on the lines after it (a line of text is never split or joined to a
 * link), and after the frontmatter when the cursor is in it (`frontmatterEnd`: where the
 * frontmatter's closing line ends, in the editor's offsets). The cursor goes to the line after
 * the links, a blank one, so no link is on the cursor's line and each image shows at once
 * (R-3.6.36). Reads no markdown: lines and blanks only.
 */
export function linkInsertion(doc: Text, head: number, frontmatterEnd: number | null, links: readonly string[]): LinkInsertion {
  const block = links.join("\n");
  const inFrontmatter = frontmatterEnd !== null && head < frontmatterEnd;
  const line = doc.lineAt(inFrontmatter ? frontmatterEnd : head);
  if (!inFrontmatter && line.text.trim() === "") {
    // A blank line becomes the links; the line break after them leaves the cursor on a blank line.
    const insert = `${block}\n`;
    return { from: line.from, insert, cursor: line.from + insert.length };
  }
  const next = line.number < doc.lines ? doc.line(line.number + 1) : null;
  if (next !== null && next.text.trim() === "") {
    // The blank line after this one is where the cursor goes.
    const insert = `\n${block}`;
    return { from: line.to, insert, cursor: line.to + insert.length + 1 };
  }
  const insert = `\n${block}\n`;
  return { from: line.to, insert, cursor: line.to + insert.length };
}
