// SPDX-License-Identifier: AGPL-3.0-or-later
// Opening a link, shared by the editor's Ctrl/Cmd+click (R-3.6.19) and a task title's click
// (R-3.6.13), so the two open a link the same way: a web address (http or https) in the browser
// through the platform's `openWebLink`, saying so when that fails; any other link once the core
// has resolved it (R-3.2.22): a note in the editor, a PDF in the in-app viewer (R-3.6.37), any
// other file as its card would (R-3.6.36), and a task as the caller says. A web link of another
// scheme opens nothing; a link the core can't resolve opens nothing, and the caller may say so.
// A place (a note, a viewable file, a task's note) opens in the shown tab, or, from the preview
// card's "Open in new tab" and "Open to the side" and the one field's link commands, in a new tab
// or the other pane through the layout's own actions (R-3.6.97, R-3.6.107).
import { useCallback } from "react";
import { useCore } from "../core/CoreProvider";
import { toCoreError } from "../core/errors";
import type { LinkRef, NotePath, Task, VaultId } from "../core/types";
import { useT } from "../i18n/useT";
import { usePlatform } from "../platform/PlatformProvider";
import { isWebAddress } from "../platform/webAddress";
import { formatHash, type Route } from "../routing/routes";
import { useInVault } from "./AppState";
import { useOpenVaultFile } from "./attachments/Attachments";
import { kindOf } from "./attachments/files";
import { ERROR_MESSAGES } from "./errors";
import { useLayoutActions } from "./layout/useLayout";
import { useToast } from "./Toast";

/** Where a place opens: in the shown tab, in a new tab right of it, or in the other pane (R-3.6.107). */
export type OpenWhere = "here" | "tab" | "beside";

/** What the caller does with the links that open in its own place. */
export interface ResolvedLinkHandlers {
  /** Shows a PDF of `vault` in the in-app viewer. */
  readonly pdf: (vault: VaultId, path: NotePath) => void;
  /**
   * Opens a task link: the note the task is written in, its index there, the note's parse of it
   * (`undefined` when the note can't be read or no longer has that task), and where it was asked
   * to open.
   */
  readonly task: (vault: VaultId, note: NotePath, task: Task | undefined, where: OpenWhere) => void;
  /** Called when the core can't resolve the link; without it such a link opens nothing silently. */
  readonly missing?: () => void;
}

/**
 * Opens a note (or a viewable file's page) of `vault`, at `line` if given: in the shown tab, or
 * `where` the layout puts a new tab or the other pane (R-3.6.107).
 */
export function useOpenNote(): (vault: VaultId, note: NotePath, line?: number, where?: OpenWhere) => void {
  const inVault = useInVault();
  const layout = useLayoutActions();
  return useCallback(
    (vault: VaultId, note: NotePath, line?: number, where: OpenWhere = "here") => {
      const route: Route = { section: "notes", path: note, ...(line === undefined ? {} : { line }), ...inVault(vault) };
      if (where === "tab") layout.openTab(route);
      else if (where === "beside") layout.openBeside(route);
      else window.location.hash = formatHash(route);
    },
    [inVault, layout],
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
 * the core resolves it. A note, a PDF or an image opens `where` asked (a PDF asked for in the shown
 * tab opens in the caller's viewer); a task through the caller, told where; any other file in the
 * system's app when asked for in the shown tab, as the notes tree's row does (R-3.6.62), and not at
 * all when asked for in a new tab or the other pane: it is no place (R-3.6.97).
 */
export function useOpenResolvedLink(): (vault: VaultId, from: NotePath, link: LinkRef, handlers: ResolvedLinkHandlers, where?: OpenWhere) => void {
  const core = useCore();
  const openWebLink = useOpenWebLink();
  const openNote = useOpenNote();
  const openFile = useOpenVaultFile();
  return useCallback(
    (vault: VaultId, from: NotePath, link: LinkRef, handlers: ResolvedLinkHandlers, where: OpenWhere = "here") => {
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
            openNote(vault, resolved.note, undefined, where);
            return;
          }
          if ("file" in resolved) {
            const kind = kindOf(resolved.file);
            // A PDF or an image is a page a tab shows, as the notes tree opens it (R-3.6.107); any
            // other file is no place, so a new tab or the other pane opens nothing (R-3.6.97).
            if (where !== "here") {
              if (kind !== "other") openNote(vault, resolved.file, undefined, where);
            } else if (kind === "pdf") handlers.pdf(vault, resolved.file);
            else openFile(vault, resolved.file);
            return;
          }
          // The core names the task by its index in its note; the note's parse gives the rest.
          const [note, index] = resolved.task;
          void core.readNote(vault, note).then(
            (doc) => {
              handlers.task(vault, note, doc.parsed.tasks[index], where);
            },
            () => {
              handlers.task(vault, note, undefined, where);
            },
          );
        },
        () => undefined,
      );
    },
    [core, openWebLink, openNote, openFile],
  );
}

/**
 * Opens `link` (written in `from` of `vault`) in a new tab or the other pane (R-3.6.97,
 * R-3.6.107): the preview card's "Open in new tab" and "Open to the side", and the one field's
 * link commands. A note or a viewable file opens there; a task link its note at the task's line,
 * as Ctrl/Cmd+click on it in a note does (R-3.6.19); a link the core can't resolve says so; a file
 * that opens in the system's app opens nothing, as its card never offers this.
 */
export function useOpenLinkIn(): (vault: VaultId, from: NotePath, link: LinkRef, where: Exclude<OpenWhere, "here">) => void {
  const openResolved = useOpenResolvedLink();
  const openNote = useOpenNote();
  const toast = useToast();
  const t = useT();
  return useCallback(
    (vault: VaultId, from: NotePath, link: LinkRef, where: Exclude<OpenWhere, "here">) => {
      openResolved(
        vault,
        from,
        link,
        {
          // A PDF asked for in a tab opens as its page, so this is never called; it would do the same.
          pdf: (fileVault, file) => {
            openNote(fileVault, file, undefined, where);
          },
          task: (noteVault, note, task) => {
            openNote(noteVault, note, task?.location.line, where);
          },
          missing: () => {
            toast({ text: t("task.linkMissing", { target: link.target }) });
          },
        },
        where,
      );
    },
    [openResolved, openNote, toast, t],
  );
}
