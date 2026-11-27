// Adding files to a note (R-3.6.38): pasted, dropped or picked with "Attach file…". Each file is
// checked against the size limit before the core sees it, named (a pasted screenshot gets a dated
// name), copied into the vault by the core, and its link comes back to be inserted at the cursor.
import type { CoreApi } from "../../core/api";
import { toCoreError, type CoreError } from "../../core/errors";
import type { NotePath, VaultId } from "../../core/types";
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

/**
 * Adds each file through the core, in order: the links to insert, the names the added files got
 * in the vault, and what failed and why.
 */
export async function addFiles(
  core: CoreApi,
  vault: VaultId,
  note: NotePath,
  files: readonly NamedFile[],
): Promise<{
  readonly links: readonly string[];
  readonly added: readonly string[];
  readonly failed: readonly { readonly name: string; readonly error: CoreError }[];
}> {
  const links: string[] = [];
  const added: string[] = [];
  const failed: { name: string; error: CoreError }[] = [];
  for (const { file, name } of files) {
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const result = await core.addAttachment(vault, note, name, bytes);
      links.push(result.link);
      added.push(fileNameOf(result.path));
    } catch (raw: unknown) {
      failed.push({ name, error: toCoreError(raw) });
    }
  }
  return { links, added, failed };
}
