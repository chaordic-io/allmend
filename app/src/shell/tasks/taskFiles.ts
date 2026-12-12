// SPDX-License-Identifier: AGPL-3.0-or-later
// Files attached to a task (R-3.6.39; decision 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o):
// copied into the vault's attachments folder by the core, as a note's are (R-3.6.38), and linked on
// lines of the task's description, so the task's attachments are the files linked from it
// (R-3.10.12) and agents and other apps see them in the markdown. The UI writes no markdown: the
// links come from the core, and `set_description` writes the lines.
import { useCallback } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { NotePath, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { addFiles, prepareFiles, refusalText } from "../attachments/attach";
import { formatSize, MAX_ATTACHMENT_BYTES } from "../attachments/files";
import { ERROR_MESSAGES } from "../errors";
import { useToast } from "../Toast";

/** The description's lines with the attached files' links after them, each on a line of its own. */
export function withLinks(lines: readonly string[], links: readonly string[]): string[] {
  return [...lines, ...links];
}

/** The files added to a task's note: their links, in order, and the names they got in the vault. */
export interface AddedTaskFiles {
  readonly links: readonly string[];
  readonly added: readonly string[];
}

/**
 * Adds `files` to the vault as attachments of the note `note` (where the task is), saying in a
 * toast which were refused and why; resolves to the links and names of those added, in order.
 */
export function useAddTaskFiles(): (vault: VaultId, note: NotePath, files: readonly File[]) => Promise<AddedTaskFiles> {
  const core = useCore();
  const intl = useIntl();
  const t = useT();
  const toast = useToast();
  return useCallback(
    async (vault, note, files) => {
      const limit = formatSize(intl, MAX_ATTACHMENT_BYTES);
      const { accepted, tooLarge } = prepareFiles(files, false, () => "");
      const refused = tooLarge[0];
      if (refused !== undefined) toast({ text: t("attach.tooLarge", { name: refused.name, limit }) });
      if (accepted.length === 0) return { links: [], added: [] };
      const { links, added, failed } = await addFiles(core, vault, note, accepted);
      const first = failed[0];
      if (first !== undefined) toast({ text: refusalText(t, first.name, first.error, limit, t(ERROR_MESSAGES[first.error.code])) });
      return { links, added };
    },
    [core, intl, t, toast],
  );
}

/**
 * Says in a toast that the files `added` are in the vault but the write linking them from the
 * task `title`'s description failed, naming them, so none is left unlinked unsaid (E13).
 */
export function useSayNotLinked(): (added: readonly string[], title: string) => void {
  const intl = useIntl();
  const t = useT();
  const toast = useToast();
  return useCallback(
    (added, title) => {
      toast({ text: t("attach.taskNotLinked", { count: added.length, names: intl.formatList(added), title }) });
    },
    [intl, t, toast],
  );
}
