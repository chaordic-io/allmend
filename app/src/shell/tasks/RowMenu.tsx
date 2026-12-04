// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId, useRef, useState, type ReactNode } from "react";
import { MenuList, type MenuItem } from "../Menu";
import { AnchoredMenu, anchorAt, type Point } from "../ui/AnchoredPopover";

export type { MenuItem } from "../Menu";

/**
 * A button that opens a short menu (a task row's priority, status and "…" menus, 06 "Task views"),
 * the app's one popup menu (../Menu.tsx). Its keys never reach the task list around it. It opens
 * on its own, or as its owner says (`open`): the status menu a list's `s` opens (R-3.6.57). Opened
 * by a right-click, its owner gives the pointer's point (`at`) and the menu opens there, kept inside
 * the window (R-3.6.157); opened by its button or a key, it hangs below the button.
 */
export function RowMenu({
  label,
  items,
  children,
  className = "",
  buttonClassName = "icon-button",
  tabbable = false,
  open: controlled,
  onOpenChange,
  title,
  at = null,
}: {
  readonly label: string;
  readonly items: readonly MenuItem[];
  readonly children: ReactNode;
  readonly className?: string;
  /** The button's look: an icon button, or a text one (capture's status button). */
  readonly buttonClassName?: string;
  /** A tab stop of its own (a note's or a list's "…"), not one of a row's actions, which the row's keys reach. */
  readonly tabbable?: boolean;
  /** Open or closed as the owner says; it is told of every change through `onOpenChange`. */
  readonly open?: boolean;
  readonly onOpenChange?: (open: boolean) => void;
  /** The button's tooltip. */
  readonly title?: string;
  /** Where the pointer was when a right-click opened it (R-3.6.157); null: below its button. */
  readonly at?: Point | null;
}) {
  const [own, setOwn] = useState(false);
  const open = controlled ?? own;
  const setOpen = (next: boolean) => {
    setOwn(next);
    onOpenChange?.(next);
  };
  const menuId = useId();
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const close = (refocus: boolean) => {
    // The button first, then the owner is told: an owner that moves the focus on (the task list,
    // back to its rows) has the last word (R-3.6.57).
    if (refocus) button.current?.focus();
    setOpen(false);
  };
  return (
    <div
      ref={root}
      className={`row-menu ${className}`}
      onKeyDown={(event) => {
        event.stopPropagation();
      }}
      onMouseDown={(event) => {
        event.stopPropagation();
      }}
    >
      <button
        ref={button}
        type="button"
        tabIndex={tabbable ? 0 : -1}
        className={`${buttonClassName} row-menu__button`}
        aria-label={label}
        title={title}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        onClick={() => {
          setOpen(!open);
        }}
      >
        {children}
      </button>
      {open && at !== null && (
        <AnchoredMenu
          id={menuId}
          anchor={anchorAt(at)}
          label={label}
          items={items}
          inside={root}
          className="row-menu__list row-menu__list--at"
          itemClassName="row-menu__item"
          onClose={close}
        />
      )}
      {open && at === null && (
        <MenuList
          id={menuId}
          label={label}
          items={items}
          inside={root}
          className="row-menu__list"
          itemClassName="row-menu__item"
          onClose={close}
        />
      )}
    </div>
  );
}
