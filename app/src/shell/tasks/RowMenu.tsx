import { useId, useRef, useState, type ReactNode } from "react";
import { MenuList, type MenuItem } from "../Menu";

export type { MenuItem } from "../Menu";

/**
 * A button that opens a short menu (a task row's priority picker and "…" menu, 06 "Task views"),
 * the app's one popup menu (../Menu.tsx). Its keys never reach the task list around it.
 */
export function RowMenu({ label, items, children, className = "" }: { readonly label: string; readonly items: readonly MenuItem[]; readonly children: ReactNode; readonly className?: string }) {
  const [open, setOpen] = useState(false);
  const menuId = useId();
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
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
        tabIndex={-1}
        className="icon-button row-menu__button"
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        onClick={() => {
          setOpen((o) => !o);
        }}
      >
        {children}
      </button>
      {open && (
        <MenuList
          id={menuId}
          label={label}
          items={items}
          inside={root}
          className="row-menu__list"
          itemClassName="row-menu__item"
          onClose={(refocus) => {
            setOpen(false);
            if (refocus) button.current?.focus();
          }}
        />
      )}
    </div>
  );
}
