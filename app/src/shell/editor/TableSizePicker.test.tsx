// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.66: the size picker on a touch screen shows its fields first, the columns field focused
// (docs/proposals/visual-tables.md §3.10, §Q9 (a), assumed 2026-12-02, not confirmed); a sweep over
// the grid shows the size, and the grid's arrows stop at its edge.
import { fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { describe, expect, it, vi } from "vitest";
import en from "../../i18n/locales/en-US.json";
import { present } from "../../test/render";
import { TableSizePicker } from "./TableSizePicker";

/** Renders in English, as the app does. */
const renderWithIntl = (ui: ReactNode) => render(<IntlProvider locale="en-US" messages={en}>{ui}</IntlProvider>);

const touchScreen = (matches: boolean) => {
  vi.spyOn(window, "matchMedia").mockImplementation(() => ({ matches, addEventListener: () => undefined, removeEventListener: () => undefined }) as unknown as MediaQueryList);
};

describe("R-3.6.66: the size picker", () => {
  it("puts its fields first on a touch screen, the columns field focused", () => {
    touchScreen(true);
    renderWithIntl(<TableSizePicker anchor={{ left: 0, top: 0, bottom: 10 }} onInsert={() => undefined} onClose={() => undefined} />);
    const dialog = screen.getByRole("dialog", { name: en["format.table"] });
    expect(dialog.firstElementChild?.tagName).toBe("FORM");
    expect(screen.getByRole("spinbutton", { name: en["table.picker.columns"] })).toHaveFocus();
  });

  it("shows the size swept to, and keeps the grid's arrows inside it", () => {
    touchScreen(false);
    const onInsert = vi.fn();
    renderWithIntl(<TableSizePicker anchor={{ left: 0, top: 0, bottom: 10 }} onInsert={onInsert} onClose={() => undefined} />);
    const grid = screen.getByRole("group", { name: en["table.picker.grid"] });
    expect(grid).toHaveFocus();
    fireEvent.mouseEnter(present(grid.querySelector('[data-columns="5"][data-rows="2"]')));
    expect(screen.getByText("5 × 2")).toBeInTheDocument();
    for (let i = 0; i < 10; i += 1) fireEvent.keyDown(grid, { key: "ArrowRight" });
    for (let i = 0; i < 10; i += 1) fireEvent.keyDown(grid, { key: "ArrowUp" });
    expect(screen.getByText("8 × 1")).toBeInTheDocument();
    fireEvent.keyDown(grid, { key: "Enter" });
    expect(onInsert).toHaveBeenCalledWith(8, 1);
  });
});
