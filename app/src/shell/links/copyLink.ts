// SPDX-License-Identifier: AGPL-3.0-or-later
// "Copy link" and drag to link (R-3.6.100; docs/proposals/friendlier-linking.md §3.6): a note's or
// task's link as plain text, `[[<link_target>]]` or `[[@id]]`, written by the core (R-3.10.38), so
// pasting it anywhere is an ordinary text paste the core parses as a link. A task without an id is
// given one first (`ensure_id`, one line-local write, in history).
import { useCallback } from "react";
import { useCore } from "../../core/CoreProvider";
import type { CoreApi } from "../../core/api";
import type { NotePath, TaskRef, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { useToast } from "../Toast";
import { ensureTaskId } from "./insertFor";

/** What a link is copied or dragged for. */
export type LinkSource = { readonly kind: "note"; readonly vault: VaultId; readonly path: NotePath } | { readonly kind: "task"; readonly task: TaskRef };

/** The MIME type a note or task dragged to be linked carries: its {@link LinkSource} as JSON. */
export const LINK_DRAG = "application/x-allmend-link";

/** The vault the link lives in: a link resolves only there (R-3.2.22). */
export const vaultOf = (source: LinkSource): VaultId => (source.kind === "note" ? source.vault : source.task.vault);

/**
 * The link's text, as the core writes it, from a note in the same vault (`from`, default the
 * source's own note). `bump`: called once a task without an id is given one, so the id shows
 * everywhere at once (the vault's revision, AppState `bump`).
 */
export async function linkTextFor(core: CoreApi, source: LinkSource, bump: () => void, from?: NotePath): Promise<string> {
  if (source.kind === "note") return core.linkFor(source.vault, from ?? source.path, { kind: "note", path: source.path, heading: null }, null, false);
  const id = await ensureTaskId(core, source.task);
  if (source.task.id === null) bump();
  return core.linkFor(source.task.vault, from ?? source.task.path, { kind: "task", id }, null, false);
}

type Loose = Readonly<Record<string, unknown>>;
const isObject = (value: unknown): value is Loose => typeof value === "object" && value !== null;

/** Whether `value` is a {@link LinkSource} in every field the link is made from. */
function isLinkSource(value: unknown): value is LinkSource {
  if (!isObject(value)) return false;
  if (value["kind"] === "note") return typeof value["vault"] === "string" && typeof value["path"] === "string";
  if (value["kind"] !== "task") return false;
  const task = value["task"];
  return (
    isObject(task) &&
    typeof task["vault"] === "string" &&
    typeof task["path"] === "string" &&
    typeof task["line"] === "number" &&
    (task["id"] === null || typeof task["id"] === "string")
  );
}

/** Reads a dragged {@link LinkSource}, or null for anything else. */
export function linkSourceOf(data: DataTransfer | null): LinkSource | null {
  const raw = data?.getData(LINK_DRAG) ?? "";
  if (raw === "") return null;
  try {
    // Another app's drag may carry anything under this type: only a whole note or task links.
    const value: unknown = JSON.parse(raw);
    return isLinkSource(value) ? value : null;
  } catch {
    // Not ours, or damaged: nothing to link.
    return null;
  }
}

/** Marks a drag as one that can also link `source` (dropped onto a note's text, R-3.6.100). */
export function offerLink(data: DataTransfer, source: LinkSource): void {
  data.setData(LINK_DRAG, JSON.stringify(source));
  // The row still moves where it did; the editor links it instead.
  data.effectAllowed = "linkMove";
}

/** "Copy link": copies the link and says "Link copied", or why it couldn't. */
export function useCopyLink(): (source: LinkSource) => void {
  const core = useCore();
  const t = useT();
  const toast = useToast();
  const { bump } = useAppState();
  return useCallback(
    (source: LinkSource) => {
      const copy = async () => {
        const text = await linkTextFor(core, source, bump);
        // The DOM types promise a clipboard, but a page outside a secure context has none.
        const clipboard = navigator.clipboard as Clipboard | undefined;
        if (clipboard === undefined) throw new Error("no clipboard");
        await clipboard.writeText(text);
      };
      copy().then(
        () => {
          toast({ text: t("link.copied") });
        },
        () => {
          toast({ text: t("link.copyFailed") });
        },
      );
    },
    [core, t, toast, bump],
  );
}
