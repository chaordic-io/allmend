// SPDX-License-Identifier: AGPL-3.0-or-later
// The formatting toolbar above a note's text (R-3.6.50): headings, bold, italic,
// strikethrough, inline code, code block, link, bullets, numbers, task, quote and insert table,
// and at its end, apart from them, "Outline" (R-3.6.101): the note's headings in a popover, to
// jump to a section from wherever the note is scrolled. A toolbar with roving focus (arrow keys,
// Home, End); the buttons keep the editor's selection and show pressed when the core's parse says
// the format is there.
import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useT } from "../../i18n/useT";
import type { MessageKey } from "../../i18n/messages";
import type { Heading } from "../../core/types";
import type { Platform } from "../../shortcuts/keymap";
import { usePressOutside } from "../usePressOutside";
import { useTouch } from "../ui/touch";
import { Outline } from "./Outline";
import type { FormatAction } from "./editorFormat";
import type { FormatState } from "./formatting";

/** A shortcut: Mod (Cmd on macOS, Ctrl elsewhere), with Alt and Shift, and the key. */
interface Keys {
  readonly key: string;
  readonly alt?: boolean;
  readonly shift?: boolean;
}

/** The shortcut as the tooltip shows it: `⌘⌥1` on macOS, `Ctrl+Alt+1` (`Strg+Alt+1`) elsewhere. */
export function shortcutLabel(keys: Keys, platform: Platform, names: { mod: string; alt: string; shift: string }): string {
  const key = keys.key.toUpperCase();
  if (platform === "mac") return `⌘${keys.alt === true ? "⌥" : ""}${keys.shift === true ? "⇧" : ""}${key}`;
  return [names.mod, ...(keys.alt === true ? [names.alt] : []), ...(keys.shift === true ? [names.shift] : []), key].join("+");
}

/** The same shortcut for `aria-keyshortcuts`. */
export function ariaShortcut(keys: Keys, platform: Platform): string {
  return [platform === "mac" ? "Meta" : "Control", ...(keys.alt === true ? ["Alt"] : []), ...(keys.shift === true ? ["Shift"] : []), keys.key.toUpperCase()].join("+");
}

const ICONS: Readonly<Record<string, ReactNode>> = {
  heading: <path d="M6 4v16M18 4v16M6 12h12" />,
  strong: <path d="M7 5h6a3.5 3.5 0 0 1 0 7H7zM7 12h7a3.5 3.5 0 0 1 0 7H7z" />,
  emphasis: <path d="M10 5h8M6 19h8M14 5l-4 14" />,
  strikethrough: <path d="M16 6.5A4 4 0 0 0 12.5 5H11a3 3 0 0 0-1 5.8M4 12h16M14.5 13.5A3 3 0 0 1 13 19h-2a4 4 0 0 1-3.5-2" />,
  code: <path d="M9 7l-5 5 5 5M15 7l5 5-5 5" />,
  link: <path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1" />,
  bullet: <path d="M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01" />,
  ordered: <path d="M10 6h10M10 12h10M10 18h10M4 4.5h1.5V9M4 9h3M4 15.5c.5-.8 2.8-.9 2.8.5S4 17.6 4 19.5h3" />,
  task: <path d="M5 4h14a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM8.5 12l2.5 2.5 4.5-5" />,
  quote: <path d="M5 6v12M10 7h10M10 12h10M10 17h7" />,
  codeBlock: <path d="M4 4h16v16H4zM9.5 9l-2.5 3 2.5 3M14.5 9l2.5 3-2.5 3" />,
  table: <path d="M4 5h16v14H4zM4 10h16M4 14.5h16M12 5v14" />,
  outline: <path d="M4 6h16M8 12h12M12 18h8M4 12h.01M8 18h.01" />,
};

function Icon({ name }: { readonly name: string }) {
  return (
    <svg className="format-toolbar__icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
      {ICONS[name]}
    </svg>
  );
}

interface ButtonSpec {
  readonly id: string;
  readonly label: MessageKey;
  readonly action: FormatAction;
  /** Whether the format is on at the selection; none for an action that only inserts. */
  readonly pressed?: (state: FormatState) => boolean;
  readonly keys?: Keys;
}

const BUTTONS: readonly ButtonSpec[] = [
  { id: "strong", label: "format.bold", action: { kind: "inline", style: "strong" }, pressed: (s) => s.strong, keys: { key: "b" } },
  { id: "emphasis", label: "format.italic", action: { kind: "inline", style: "emphasis" }, pressed: (s) => s.emphasis, keys: { key: "i" } },
  { id: "strikethrough", label: "format.strikethrough", action: { kind: "inline", style: "strikethrough" }, pressed: (s) => s.strikethrough },
  { id: "code", label: "format.code", action: { kind: "inline", style: "code" }, pressed: (s) => s.code },
  { id: "codeBlock", label: "format.codeBlock", action: { kind: "codeBlock" }, pressed: (s) => s.codeBlock, keys: { key: "c", alt: true } },
  { id: "link", label: "format.link", action: { kind: "link" }, pressed: (s) => s.link, keys: { key: "k" } },
  { id: "bullet", label: "format.bullets", action: { kind: "list", list: "bullet" }, pressed: (s) => s.bullet, keys: { key: "8", shift: true } },
  { id: "ordered", label: "format.numbers", action: { kind: "list", list: "ordered" }, pressed: (s) => s.ordered, keys: { key: "7", shift: true } },
  { id: "task", label: "format.task", action: { kind: "list", list: "task" }, pressed: (s) => s.task, keys: { key: "9", shift: true } },
  { id: "quote", label: "format.quote", action: { kind: "quote" }, pressed: (s) => s.quote },
  { id: "table", label: "format.table", action: { kind: "table" } },
];

const LEVELS: readonly { readonly level: number; readonly label: MessageKey; readonly keys?: Keys }[] = [
  { level: 1, label: "format.heading1", keys: { key: "1", alt: true } },
  { level: 2, label: "format.heading2", keys: { key: "2", alt: true } },
  { level: 3, label: "format.heading3", keys: { key: "3", alt: true } },
  { level: 0, label: "format.plain" },
];

/** The toolbar's "Outline" (R-3.6.101): the note's outline, whose popover the note opens and closes. */
export interface ToolbarOutline {
  readonly headings: readonly Heading[];
  /** The index of the heading the view's top is in, or null. */
  readonly current: number | null;
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  /** Jumps to the heading at `index` (the popover closes first). */
  readonly onJump: (index: number) => void;
  /**
   * Escape in the popover closes it and puts the focus back on the toolbar's button; opened
   * from elsewhere (the one field's "Go to heading…"), this puts it back there instead.
   */
  readonly onEscape?: () => void;
}

export function FormatToolbar({
  state,
  platform,
  onAction,
  outline,
}: {
  readonly state: FormatState;
  readonly platform: Platform;
  /** Runs an action; `button` is the button pressed (Insert table's size picker opens at it). */
  readonly onAction: (action: FormatAction, button?: HTMLElement) => void;
  readonly outline: ToolbarOutline;
}) {
  const t = useT();
  const names = { mod: t("shortcut.mod"), alt: t("shortcut.alt"), shift: t("shortcut.shift") };
  // On a touch screen the toolbar is how text is formatted (06 "Mobile specifics"): its buttons
  // name no shortcut there, in their tooltips or to assistive technology (R-3.6.50).
  const touch = useTouch();
  const shortcutOf = (keys?: Keys): Keys | undefined => (touch ? undefined : keys);
  const tip = (label: string, keys?: Keys) => {
    const shown = shortcutOf(keys);
    return shown === undefined ? label : t("format.withShortcut", { label, shortcut: shortcutLabel(shown, platform, names) });
  };
  const ariaKeys = (keys?: Keys) => {
    const shown = shortcutOf(keys);
    return shown === undefined ? {} : { "aria-keyshortcuts": ariaShortcut(shown, platform) };
  };
  const bar = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState(0);
  const [menuOpen, setMenuOpen] = useState(false);
  const menuId = useId();
  const menu = useRef<HTMLDivElement>(null);
  const menuButton = useRef<HTMLButtonElement>(null);
  /** Whether `target` is the menu or its button, which a press or the focus may go to while it stays open. */
  const inMenu = (target: EventTarget | null) =>
    target instanceof Node && (menu.current?.contains(target) === true || menuButton.current?.contains(target) === true);
  // A press anywhere else (the note's text, another button) closes the menu, as the WAI-ARIA
  // menu button pattern does; the focus stays where the press puts it.
  usePressOutside(menuOpen, [menu, menuButton], () => {
    setMenuOpen(false);
  });

  useEffect(() => {
    if (menuOpen) menu.current?.querySelector<HTMLElement>('[aria-checked="true"], [role="menuitemradio"]')?.focus();
  }, [menuOpen]);

  const outlineId = useId();
  const outlineButton = useRef<HTMLButtonElement>(null);
  const outlinePopover = useRef<HTMLDivElement>(null);
  const { open: outlineOpen, onOpenChange: setOutlineOpen } = outline;
  // As the heading menu: a press anywhere but the popover or its button closes it (R-3.6.101).
  usePressOutside(outlineOpen, [outlinePopover, outlineButton], () => {
    setOutlineOpen(false);
  });
  const outlineHasHeadings = outline.headings.length > 0;
  // Escape closes it wherever the focus is in it (R-3.6.101). Without headings the popover holds
  // nothing to focus, so it takes the focus itself as it opens, however it opened (a click, which
  // keeps the focus in the text, or "Go to heading…"); with headings the list takes it.
  useEffect(() => {
    if (outlineOpen && !outlineHasHeadings) outlinePopover.current?.focus();
  }, [outlineOpen, outlineHasHeadings]);
  const escapeOutline = () => {
    setOutlineOpen(false);
    if (outline.onEscape === undefined) outlineButton.current?.focus();
    else outline.onEscape();
  };

  const items = () => [...(bar.current?.querySelectorAll<HTMLElement>(":scope > button") ?? [])];
  const moveTo = (index: number) => {
    const all = items();
    const next = (index + all.length) % all.length;
    setActive(next);
    all[next]?.focus();
  };
  const onBarKey = (event: KeyboardEvent<HTMLDivElement>) => {
    // The heading menu and the outline's popover have keys of their own.
    if (event.target instanceof HTMLElement && event.target.closest('[role="menu"], .format-toolbar__outline') !== null) return;
    const map: Record<string, () => void> = {
      ArrowRight: () => {
        moveTo(active + 1);
      },
      ArrowLeft: () => {
        moveTo(active - 1);
      },
      Home: () => {
        moveTo(0);
      },
      End: () => {
        moveTo(items().length - 1);
      },
    };
    const go = map[event.key];
    if (go === undefined) return;
    event.preventDefault();
    go();
  };

  const closeMenu = (refocus: boolean) => {
    setMenuOpen(false);
    if (refocus) items()[0]?.focus();
  };
  const onMenuKey = (event: KeyboardEvent<HTMLDivElement>) => {
    const entries = [...(menu.current?.querySelectorAll<HTMLElement>('[role="menuitemradio"]') ?? [])];
    const at = entries.indexOf(document.activeElement as HTMLElement);
    const focus = (i: number) => entries[(i + entries.length) % entries.length]?.focus();
    if (event.key === "ArrowDown") focus(at + 1);
    else if (event.key === "ArrowUp") focus(at - 1);
    else if (event.key === "Home") focus(0);
    else if (event.key === "End") focus(entries.length - 1);
    else if (event.key === "Escape" || event.key === "Tab") closeMenu(event.key === "Escape");
    else return;
    if (event.key !== "Tab") event.preventDefault();
  };

  const headingLabel = t(LEVELS.find((l) => l.level === state.heading)?.label ?? "format.heading");
  // Buttons never take the focus from the text on a click: the selection they act on stays.
  const keepSelection = (event: { preventDefault: () => void }) => {
    event.preventDefault();
  };

  return (
    <div ref={bar} className="format-toolbar" role="toolbar" aria-label={t("format.toolbar")} onKeyDown={onBarKey}>
      <button
        ref={menuButton}
        type="button"
        className="format-toolbar__button format-toolbar__button--menu"
        tabIndex={active === 0 ? 0 : -1}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        aria-controls={menuOpen ? menuId : undefined}
        aria-label={t("format.headingMenu", { current: headingLabel })}
        title={t("format.heading")}
        onMouseDown={keepSelection}
        onFocus={() => {
          setActive(0);
        }}
        onClick={() => {
          setMenuOpen((open) => !open);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            setMenuOpen(true);
          }
        }}
      >
        <Icon name="heading" />
        <span className="format-toolbar__level" aria-hidden="true">
          {state.heading === 0 ? "" : String(state.heading)}
        </span>
      </button>
      {menuOpen && (
        <div ref={menu} id={menuId} className="format-toolbar__menu" role="menu"
          aria-label={t("format.heading")}
          onKeyDown={onMenuKey}
          onBlur={(event) => {
            // The focus leaving for anything but the menu or its button closes it.
            if (!inMenu(event.relatedTarget)) setMenuOpen(false);
          }}
        >
          {LEVELS.map((entry) => (
            <button
              key={entry.level}
              type="button"
              role="menuitemradio"
              aria-checked={state.heading === entry.level}
              className={`format-toolbar__menu-item format-toolbar__menu-item--h${String(entry.level)}`}
              tabIndex={-1}
              onMouseDown={keepSelection}
              {...ariaKeys(entry.keys)}
              {...(shortcutOf(entry.keys) === undefined ? {} : { title: tip(t(entry.label), entry.keys) })}
              onClick={() => {
                closeMenu(false);
                onAction({ kind: "heading", level: entry.level });
              }}
            >
              {t(entry.label)}
            </button>
          ))}
        </div>
      )}
      {BUTTONS.map((button, index) => (
        <button
          key={button.id}
          type="button"
          className="format-toolbar__button"
          tabIndex={active === index + 1 ? 0 : -1}
          {...(button.pressed === undefined ? {} : { "aria-pressed": button.pressed(state) })}
          aria-label={t(button.label)}
          title={tip(t(button.label), button.keys)}
          {...ariaKeys(button.keys)}
          onMouseDown={keepSelection}
          onFocus={() => {
            setActive(index + 1);
          }}
          onClick={(event) => {
            onAction(button.action, event.currentTarget);
          }}
        >
          <Icon name={button.id} />
        </button>
      ))}
      {/* At the end, apart from the styles: the outline, to jump to a section (R-3.6.101). */}
      <button
        ref={outlineButton}
        type="button"
        className="format-toolbar__button format-toolbar__button--outline"
        tabIndex={active === BUTTONS.length + 1 ? 0 : -1}
        aria-expanded={outlineOpen}
        aria-controls={outlineOpen ? outlineId : undefined}
        onMouseDown={keepSelection}
        onFocus={() => {
          setActive(BUTTONS.length + 1);
        }}
        onClick={() => {
          setOutlineOpen(!outlineOpen);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" && !outlineOpen) {
            event.preventDefault();
            setOutlineOpen(true);
          } else if (event.key === "Escape" && outlineOpen) {
            // Escape closes the popover from its button too, the focus staying here.
            event.preventDefault();
            event.stopPropagation();
            setOutlineOpen(false);
          }
        }}
      >
        <Icon name="outline" />
        <span>{t("outline.title")}</span>
      </button>
      {outlineOpen && (
        <div
          ref={outlinePopover}
          id={outlineId}
          className="format-toolbar__outline"
          tabIndex={-1}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            event.preventDefault();
            event.stopPropagation();
            escapeOutline();
          }}
          onBlur={(event) => {
            // The focus leaving the popover and its button (Tab into the text) closes it, as the
            // heading menu closes on Tab, so it never stays open over the text.
            const to = event.relatedTarget;
            const kept = to instanceof Node && (outlinePopover.current?.contains(to) === true || outlineButton.current?.contains(to) === true);
            if (!kept) setOutlineOpen(false);
          }}
        >
          <Outline
            headings={outline.headings}
            current={outline.current}
            autoFocus
            onJump={(index) => {
              setOutlineOpen(false);
              outline.onJump(index);
            }}
            onEscape={escapeOutline}
          />
        </div>
      )}
    </div>
  );
}
