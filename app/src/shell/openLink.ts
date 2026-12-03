// SPDX-License-Identifier: AGPL-3.0-or-later
// Opening a link, shared by the editor's Ctrl/Cmd+click (R-3.6.19) and a task title's click
// (R-3.6.13), so the two open a link the same way: a web address (http or https) in the browser
// through the platform's `openWebLink`, saying so when that fails; any other link once the core
// has resolved it (R-3.2.22): a note in the editor, a PDF in the in-app viewer (R-3.6.37), any
// other file as its card would (R-3.6.36), and a task as the caller says. A web link of another
// scheme opens nothing; a link the core can't resolve opens nothing, and the caller may say so.
import { useCallback } from "react";
import { useCore } from "../core/CoreProvider";
import { toCoreError } from "../core/errors";
import type { LinkRef, NotePath, Task, VaultId } from "../core/types";
import { useT } from "../i18n/useT";
import { usePlatform } from "../platform/PlatformProvider";
import { isWebAddress } from "../platform/webAddress";
import { formatHash } from "../routing/routes";
import { useInVault } from "./AppState";
import { useOpenVaultFile } from "./attachments/Attachments";
import { kindOf } from "./attachments/files";
import { ERROR_MESSAGES } from "./errors";
import { useToast } from "./Toast";

/** What the caller does with the links that open in its own place. */
export interface ResolvedLinkHandlers {
  /** Shows a PDF of `vault` in the in-app viewer. */
  readonly pdf: (vault: VaultId, path: NotePath) => void;
  /**
   * Opens a task link: the note the task is written in, its index there, and the note's parse of
   * it (`undefined` when the note can't be read or no longer has that task).
   */
  readonly task: (vault: VaultId, note: NotePath, task: Task | undefined) => void;
  /** Called when the core can't resolve the link; without it such a link opens nothing silently. */
  readonly missing?: () => void;
}

/** Opens a note of `vault` in the editor, at `line` if given. */
export function useOpenNote(): (vault: VaultId, note: NotePath, line?: number) => void {
  const inVault = useInVault();
  return useCallback(
    (vault: VaultId, note: NotePath, line?: number) => {
      window.location.hash = formatHash({ section: "notes", path: note, ...(line === undefined ? {} : { line }), ...inVault(vault) });
    },
    [inVault],
  );
}

/**
 * Opens a web address in the browser through the platform, saying in a toast when that fails
 * (the shell refuses it, or it is no http or https address): a link in a note or a task title
 * and a web bookmark (R-3.6.105) fail the same way.
 */
export function useOpenWebLink(): (address: string) => void {
  const platform = usePlatform();
  const toast = useToast();
  const t = useT();
  return useCallback(
    (address: string) => {
      platform.openWebLink(address).catch((raw: unknown) => {
        toast({ text: t("task.openLinkFailed", { target: address, reason: t(ERROR_MESSAGES[toCoreError(raw).code]) }) });
      });
    },
    [platform, toast, t],
  );
}

/**
 * Opens `link` (written in `from` of `vault`): a web address in the browser, anything else as
 * the core resolves it.
 */
export function useOpenResolvedLink(): (vault: VaultId, from: NotePath, link: LinkRef, handlers: ResolvedLinkHandlers) => void {
  const core = useCore();
  const openWebLink = useOpenWebLink();
  const openNote = useOpenNote();
  const openFile = useOpenVaultFile();
  return useCallback(
    (vault: VaultId, from: NotePath, link: LinkRef, handlers: ResolvedLinkHandlers) => {
      if (link.kind === "external") {
        // Only http and https addresses open (R-3.6.13, R-3.10.13); the others stay text.
        if (!isWebAddress(link.target)) return;
        openWebLink(link.target);
        return;
      }
      void core.resolveLink(vault, from, link).then(
        (resolved) => {
          if (resolved === null) {
            handlers.missing?.();
            return;
          }
          if ("note" in resolved) {
            openNote(vault, resolved.note);
            return;
          }
          if ("file" in resolved) {
            if (kindOf(resolved.file) === "pdf") handlers.pdf(vault, resolved.file);
            else openFile(vault, resolved.file);
            return;
          }
          // The core names the task by its index in its note; the note's parse gives the rest.
          const [note, index] = resolved.task;
          void core.readNote(vault, note).then(
            (doc) => {
              handlers.task(vault, note, doc.parsed.tasks[index]);
            },
            () => {
              handlers.task(vault, note, undefined);
            },
          );
        },
        () => undefined,
      );
    },
    [core, openWebLink, openNote, openFile],
  );
}
