// SPDX-License-Identifier: AGPL-3.0-or-later
// Files and notes attached to a task (R-3.6.39; decision
// 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list): a file is copied into
// the vault's attachments folder and its link written into the task's `Context:` list by the
// core in one call (`attachToTask`), as the CLI and MCP attach one; a note's link goes into the
// same list (`set_context`), as "Link a note…" writes it. The UI writes no markdown.
import { useCallback } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { NotePath, TaskRef } from "../../core/types";
import { useT } from "../../i18n/useT";
import { prepareFiles, refusalText } from "../attachments/attach";
import { formatSize, MAX_ATTACHMENT_BYTES } from "../attachments/files";
import { ERROR_MESSAGES } from "../errors";
import { useToast } from "../Toast";

/** What is picked for a task being added: files, notes, and whether to make a new note for it. */
export interface Picked {
  readonly files: readonly File[];
  readonly notes: readonly { readonly path: NotePath; readonly title: string }[];
  readonly newNote: boolean;
}

export const NOTHING_PICKED: Picked = { files: [], notes: [], newNote: false };

/** Whether anything is picked. */
export function anyPicked(picked: Picked): boolean {
  return picked.files.length > 0 || picked.notes.length > 0 || picked.newNote;
}

/**
 * Attaches `files` to the task `task`, one by one, saying in a toast which were refused and why
 * (too large before anything is read; the core's refusal after); resolves to how many were
 * attached.
 */
export function useAttachFiles(): (task: TaskRef, files: readonly File[]) => Promise<number> {
  const core = useCore();
  const intl = useIntl();
  const t = useT();
  const toast = useToast();
  return useCallback(
    async (task, files) => {
      const limit = formatSize(intl, MAX_ATTACHMENT_BYTES);
      const { accepted, tooLarge } = prepareFiles(files, false, () => "");
      const refused = tooLarge[0];
      if (refused !== undefined) toast({ text: t("attach.tooLarge", { name: refused.name, limit }) });
      let attached = 0;
      let failed: string | null = null;
      for (const { file, name } of accepted) {
        try {
          await core.attachToTask(task, name, new Uint8Array(await file.arrayBuffer()));
          attached += 1;
        } catch (raw: unknown) {
          const error = toCoreError(raw);
          failed ??= refusalText(t, name, error, limit, t(ERROR_MESSAGES[error.code]));
        }
      }
      if (failed !== null) toast({ text: failed });
      return attached;
    },
    [core, intl, t, toast],
  );
}
