// SPDX-License-Identifier: AGPL-3.0-or-later
// Opening the links in a task's title (R-3.6.13, R-3.6.14; docs/decisions/2026-11-28-links-in-a-
// task-title-open-on-a-click-the-rest-of-the-title-.md): a note in the editor, a task link the
// task's details, a PDF in the in-app viewer and any other file as its card would, a web address
// in the browser (openLink.ts). The core resolves the link (R-3.2.22); the UI only reads the kind
// the core gave it.
import { useCallback } from "react";
import { formatHash } from "../../routing/routes";
import { useInVault } from "../AppState";
import type { LinkRef, NotePath, TaskId, TaskRow, TitleMark, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useOpenResolvedLink } from "../openLink";
import { useToast } from "../Toast";
import { isWebAddress } from "../../platform/webAddress";
import type { OpenedTask } from "./useTaskActions";

// The web addresses that open are the platform's rule (both platforms refuse the others).
export { isWebAddress } from "../../platform/webAddress";

/**
 * The link a title mark opens, if it opens one: every link the core marked, except a web link
 * that isn't an `http` or `https` address (`mailto:`, `file:`), which stays marked text
 * (product owner 2026-11-28).
 */
export function openableLink(mark: TitleMark): LinkRef | null {
  const link = mark.link;
  if (mark.kind !== "link" || link === undefined) return null;
  if (link.kind === "external" && !isWebAddress(link.target)) return null;
  return link;
}

/** The first link in a row's title that opens (Mod+Enter, R-3.6.14). */
export function firstLink(row: TaskRow): LinkRef | null {
  const sorted = [...row.title_marks].sort((a, b) => a.span.start - b.span.start);
  for (const mark of sorted) {
    const link = openableLink(mark);
    if (link !== null) return link;
  }
  return null;
}

/**
 * Opens a link of `row`'s title, as the editor's Ctrl/Cmd+click does (openLink.ts): a web address
 * in the browser, a task link that task's details through `onTask` and a PDF the in-app viewer
 * through `onPdf` (R-3.6.37); a link the core can't resolve says "“<target>” isn't in this vault"
 * and opens nothing (R-3.6.13).
 */
export function useOpenTitleLink(onTask: (task: OpenedTask) => void, onPdf: (vault: VaultId, path: NotePath) => void): (row: TaskRow, link: LinkRef) => void {
  const openResolved = useOpenResolvedLink();
  const toast = useToast();
  const t = useT();
  return useCallback(
    (row: TaskRow, link: LinkRef) => {
      // A task link's target is the task's `@id`; a task its note no longer has opens nothing.
      const id = link.target as TaskId;
      openResolved(row.vault, row.path, link, {
        pdf: onPdf,
        task: (vault, note, task) => {
          if (task !== undefined) onTask({ ref: { vault, path: note, line: task.location.line, id }, id, title: task.title });
        },
        missing: () => {
          toast({ text: t("task.linkMissing", { target: link.target }) });
        },
      });
    },
    [openResolved, toast, t, onTask, onPdf],
  );
}

/** A linked task's note, at the task's line: a task card's "Open note" beside a list (R-3.6.97). */
export function useOpenTaskNote(): (task: Pick<TaskRow, "vault" | "path" | "line">) => void {
  const inVault = useInVault();
  return useCallback(
    (task) => {
      window.location.hash = formatHash({ section: "notes", path: task.path, line: task.line, ...inVault(task.vault) });
    },
    [inVault],
  );
}
