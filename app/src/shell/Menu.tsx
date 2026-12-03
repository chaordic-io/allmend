// SPDX-License-Identifier: AGPL-3.0-or-later
// One popup menu (the ARIA menu pattern) for every menu the app opens: a task row's menus and the
// notes tree's context menu. It takes focus on its first item, the arrow keys move (wrapping),
// Enter or a click chooses, and Escape or a press anywhere else closes it. Its keys never reach
// the list or tree around it.
import { useEffect, useRef, type CSSProperties, type RefObject } from "react";

export interface MenuItem {
  readonly key: string;
  readonly label: string;
  readonly onSelect: () => void;
  /** Shown as chosen (a priority picker's current value), or, with `toggle`, as on. */
  readonly checked?: boolean;
  /** A setting turned on and off (`menuitemcheckbox`; the Notes menu's "Show done and archived
   * projects", R-3.6.60), not one of a set of choices (`menuitemradio`). */
  readonly toggle?: boolean;
  readonly danger?: boolean;
  /** A line that says why nothing can be done here (R-3.6.61): it can be read and reached, not chosen. */
  readonly disabled?: boolean;
  /**
   * The set of choices it is one of (`menuitemradio`, `checked` saying which is chosen), in a menu
   * that also has plain actions: a table column's alignment among its other actions.
   */
  readonly group?: string;
  /** A line drawn before it, setting it apart from the items above. */
  readonly separator?: boolean;
  /** A heading drawn before it (after its line), naming the group it starts: "Open recent". */
  readonly heading?: string;
  /** A second, smaller line under the label: a recent vault's folder (R-3.6.149). */
  readonly detail?: string;
}

const ITEMS = '[role="menuitem"], [role="menuitemradio"], [role="menuitemcheckbox"]';

export function MenuList({
  id,
  label,
  items,
  onClose,
  inside,
  className,
  itemClassName,
  style,
}: {
  readonly id?: string;
  readonly label: string;
  readonly items: readonly MenuItem[];
  /** Closes the menu; `refocus` when focus should go back to what opened it (Escape). */
  readonly onClose: (refocus: boolean) => void;
  /** What a press does not close the menu in (the button that toggles it); the menu itself always. */
  readonly inside?: RefObject<HTMLElement | null>;
  readonly className: string;
  readonly itemClassName: string;
  readonly style?: CSSProperties;
}) {
  const list = useRef<HTMLUListElement>(null);
  const close = useRef(onClose);
  useEffect(() => {
    close.current = onClose;
  });
  useEffect(() => {
    list.current?.querySelector<HTMLElement>(ITEMS)?.focus();
    // By the event's path, not its target: inside the editor's shadow root (a `query` block's
    // list) the document sees the shadow host as the target of every press.
    const away = (event: MouseEvent) => {
      const path = event.composedPath();
      const within = [list.current, inside?.current].some((el) => el !== null && el !== undefined && path.includes(el));
      if (!within) close.current(false);
    };
    document.addEventListener("mousedown", away);
    return () => {
      document.removeEventListener("mousedown", away);
    };
  }, [inside]);
  const onKeyDown = (event: React.KeyboardEvent) => {
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      close.current(true);
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const options = [...(list.current?.querySelectorAll<HTMLElement>(ITEMS) ?? [])];
    // `:focus`, not `document.activeElement`, which is the shadow host inside the editor.
    const at = options.findIndex((o) => o.matches(":focus"));
    options[(at + (event.key === "ArrowDown" ? 1 : -1) + options.length) % options.length]?.focus();
  };
  // A menu of choices only (a priority picker) is all radio items; one with groups has them for its groups only.
  const grouped = items.some((item) => item.group !== undefined);
  const hasChecks = !grouped && items.some((item) => item.toggle !== true && item.checked !== undefined);
  const roleOf = (item: MenuItem) => (item.toggle === true ? "menuitemcheckbox" : item.group !== undefined || hasChecks ? "menuitemradio" : "menuitem");
  return (
    <ul ref={list} id={id} role="menu" aria-label={label} className={className} style={style} onKeyDown={onKeyDown}>
      {items.flatMap((item) => [
        ...(item.separator === true ? [<li key={`${item.key}-separator`} role="separator" className="menu__separator" />] : []),
        ...(item.heading === undefined
          ? []
          : [
              <li key={`${item.key}-heading`} role="presentation" className="menu__heading">
                {item.heading}
              </li>,
            ]),
        <li key={item.key} role="none">
          <button
            type="button"
            role={roleOf(item)}
            {...(roleOf(item) !== "menuitem" ? { "aria-checked": item.checked === true } : {})}
            {...(item.disabled === true ? { "aria-disabled": true } : {})}
            className={`${itemClassName}${item.danger === true ? ` ${itemClassName}--danger` : ""}`}
            onClick={(event) => {
              event.stopPropagation();
              if (item.disabled === true) return;
              close.current(false);
              item.onSelect();
            }}
          >
            {item.toggle === true && (
              <svg className="menu__check" viewBox="0 0 16 16" aria-hidden="true">
                <rect x="1.5" y="1.5" width="13" height="13" rx="3" />
                {item.checked === true && <path d="M4.5 8.5l2.5 2.5L11.5 5.5" />}
              </svg>
            )}
            {item.detail === undefined ? (
              item.label
            ) : (
              <span className="menu__lines">
                <span>{item.label}</span>
                <span className="menu__detail">{item.detail}</span>
              </span>
            )}
          </button>
        </li>,
      ])}
    </ul>
  );
}
