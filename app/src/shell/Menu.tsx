// One popup menu (the ARIA menu pattern) for every menu the app opens: a task row's menus and the
// notes tree's context menu. It takes focus on its first item, the arrow keys move (wrapping),
// Enter or a click chooses, and Escape or a press anywhere else closes it. Its keys never reach
// the list or tree around it.
import { useEffect, useRef, type CSSProperties, type RefObject } from "react";

export interface MenuItem {
  readonly key: string;
  readonly label: string;
  readonly onSelect: () => void;
  /** Shown as chosen (a priority picker's current value). */
  readonly checked?: boolean;
  readonly danger?: boolean;
  /** A line that says why nothing can be done here (R-3.6.61): it can be read and reached, not chosen. */
  readonly disabled?: boolean;
}

const ITEMS = '[role="menuitem"], [role="menuitemradio"]';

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
  const hasChecks = items.some((item) => item.checked !== undefined);
  return (
    <ul ref={list} id={id} role="menu" aria-label={label} className={className} style={style} onKeyDown={onKeyDown}>
      {items.map((item) => (
        <li key={item.key} role="none">
          <button
            type="button"
            role={hasChecks ? "menuitemradio" : "menuitem"}
            {...(hasChecks ? { "aria-checked": item.checked === true } : {})}
            {...(item.disabled === true ? { "aria-disabled": true } : {})}
            className={`${itemClassName}${item.danger === true ? ` ${itemClassName}--danger` : ""}`}
            onClick={(event) => {
              event.stopPropagation();
              if (item.disabled === true) return;
              close.current(false);
              item.onSelect();
            }}
          >
            {item.label}
          </button>
        </li>
      ))}
    </ul>
  );
}
