// SPDX-License-Identifier: AGPL-3.0-or-later
// The "Make into tasks" tip (R-3.6.136; docs/proposals/list-to-tasks.md §3.2): one button on the
// anchored popover (../ui/AnchoredPopover.tsx) beside a selection that takes in list items. It
// never takes the focus (the typing stays in the text; Tab there indents); a press on it keeps the
// text's focus and selection, and a tap runs it as a click does (the touch rule, ../ui/touch.ts).
// When and where it shows is ./tasksTip.ts's.
import type { Platform } from "../../shortcuts/keymap";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { AnchoredPopover, type Anchor } from "../ui/AnchoredPopover";

/** The most the tip takes, for its placement (CSS `.tasks-tip`). */
const TIP_WIDTH = 260;
const TIP_HEIGHT = 46;

type Translate = (key: MessageKey, values?: Record<string, string | number>) => string;

/** Alt+Enter as the tip shows it: `⌥↩` on macOS, `Alt+Enter` (in the language's key names) elsewhere. */
export function tipShortcut(t: Translate, platform: Platform): string {
  return platform === "mac" ? "⌥↩" : `${t("shortcut.alt")}+${t("shortcut.enter")}`;
}

/**
 * Alt+Enter in words, for the announcement: Option+Return on macOS, Apple's names for the keys
 * (matching the `⌥↩` the tip shows; docs/proposals/list-to-tasks.md "Built", assumed 2026-12-02).
 */
export function tipShortcutWords(t: Translate, platform: Platform): string {
  return platform === "mac" ? `${t("shortcut.option")}+${t("shortcut.return")}` : `${t("shortcut.alt")}+${t("shortcut.enter")}`;
}

export function MakeTasksTip({
  anchor,
  count,
  platform,
  onRun,
  onClose,
}: {
  readonly anchor: Anchor;
  /** How many items it makes tasks, nested ones included. */
  readonly count: number;
  readonly platform: Platform;
  readonly onRun: () => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  return (
    <AnchoredPopover anchor={anchor} label={t("listTasks.command")} className="tasks-tip" width={TIP_WIDTH} height={TIP_HEIGHT} autoFocus={false} onClose={onClose}>
      <button
        type="button"
        className="button tasks-tip__button"
        aria-keyshortcuts="Alt+Enter"
        onMouseDown={(event) => {
          // The text keeps its focus and its selection.
          event.preventDefault();
        }}
        onClick={onRun}
      >
        {t("listTasks.tip", { count })}
        <kbd className="kbd kbd--quiet" aria-hidden="true">
          {tipShortcut(t, platform)}
        </kbd>
      </button>
    </AnchoredPopover>
  );
}
