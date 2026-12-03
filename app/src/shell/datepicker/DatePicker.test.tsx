// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import type { PlainDate, WeekdayName } from "../../core/types";
import { DATE_FORMAT_STORAGE_KEY } from "../../i18n/dateFormat";
import { I18nProvider } from "../../i18n/I18nProvider";
import { createFakeCore } from "../../test/fakeCore";
import { DatePicker, type DateChoice } from "./DatePicker";

// R-3.6.14, R-3.6.17 (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).

afterEach(() => {
  window.localStorage.clear();
});

/** Lets the catalogue and the core's answers arrive. */
async function settle() {
  for (let i = 0; i < 3; i += 1) await act(() => Promise.resolve());
}

async function renderPicker({
  value = "2026-11-27" as PlainDate,
  locale = "en-US",
  weekStart = "monday",
  inline = false,
}: { value?: PlainDate | null; locale?: string; weekStart?: WeekdayName; inline?: boolean } = {}) {
  const onChange = vi.fn<(value: PlainDate | null, how: DateChoice) => void>();
  render(
    <CoreProvider core={createFakeCore()}>
      <I18nProvider languages={[locale]}>
        <DatePicker label="Due date" value={value} weekStart={weekStart} inline={inline} onChange={onChange} />
      </I18nProvider>
    </CoreProvider>,
  );
  // The catalogue and the capture grammar's date order load after the first render.
  await settle();
  return { onChange, field: screen.getByRole("textbox", { name: "Due date" }) };
}

describe("the date field", () => {
  it("shows the date in the language's digits, or in the format chosen in Settings", async () => {
    expect((await renderPicker()).field).toHaveValue("11/27/2026");
  });

  // R-3.6.14: a date is typed with separators, so phones get the full keyboard: iOS's numeric
  // pad has only the digits 0-9, and the decimal pad gives "," in de and fr.
  it("asks phones for the full keyboard, which has the date separators", async () => {
    expect((await renderPicker()).field).not.toHaveAttribute("inputmode");
  });

  it("follows de-CH's own form", async () => {
    await renderPicker({ locale: "de-CH" });
    await screen.findByRole("button", { name: "Datum wählen" });
    expect(screen.getByRole("textbox", { name: "Due date" })).toHaveValue("27.11.2026");
  });

  it("uses a fixed format when one is chosen, and reads typed dates in its order", async () => {
    window.localStorage.setItem(DATE_FORMAT_STORAGE_KEY, "dmy-dot");
    const { field, onChange } = await renderPicker();
    expect(field).toHaveValue("27.11.2026");
    fireEvent.change(field, { target: { value: "3.4.2027" } });
    fireEvent.blur(field);
    expect(onChange).toHaveBeenLastCalledWith("2027-04-03", "typed");
    expect(field).toHaveValue("03.04.2027");
  });

  // R-3.6.7, R-3.7.12: with "Follow language" a typed date is read in the capture grammar's order
  // (the core's), day-first for every launch locale but en-US, so `3/4` is 3 April in Swedish as
  // in quick capture; the field still shows Intl's form. Regression: sv read it year-first.
  it.each([
    ["sv", "2027-04-03", "2027-04-03"],
    ["de-CH", "2027-04-03", "03.04.2027"],
    ["en-GB", "2027-04-03", "03/04/2027"],
    ["en-US", "2027-03-04", "03/04/2027"],
    ["fi", "2027-04-03", "03.04.2027"],
    ["nb", "2027-04-03", "03.04.2027"],
  ])("reads 3/4 in the capture grammar's order in %s", async (locale, date, shown) => {
    const { field, onChange } = await renderPicker({ locale });
    // The locale's catalogue has loaded, then the order for its grammar.
    await waitFor(() => {
      expect(document.documentElement.lang).toBe(locale);
    });
    await settle();
    fireEvent.change(field, { target: { value: "3/4/2027" } });
    fireEvent.blur(field);
    expect(onChange).toHaveBeenLastCalledWith(date, "typed");
    expect(field).toHaveValue(shown);
    // Without a year: the same day and month, this year.
    fireEvent.change(field, { target: { value: "3/4" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(onChange).toHaveBeenLastCalledWith(`${String(new Date().getFullYear())}-${date.slice(5)}`, "entered");
    // ISO is ISO whatever the order.
    fireEvent.change(field, { target: { value: "2027-12-01" } });
    fireEvent.blur(field);
    expect(onChange).toHaveBeenLastCalledWith("2027-12-01", "typed");
  });

  it("saves on Enter, and an emptied field as no date", async () => {
    const { field, onChange } = await renderPicker();
    fireEvent.change(field, { target: { value: "12/24/2026" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(onChange).toHaveBeenLastCalledWith("2026-12-24", "entered");
    fireEvent.change(field, { target: { value: "" } });
    fireEvent.blur(field);
    expect(onChange).toHaveBeenLastCalledWith(null, "typed");
  });

  it("leaving the field unchanged saves nothing; text that isn't a date says how to write one", async () => {
    const { field, onChange } = await renderPicker();
    fireEvent.blur(field);
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.change(field, { target: { value: "next week" } });
    fireEvent.blur(field);
    expect(onChange).not.toHaveBeenCalled();
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(field).toHaveAccessibleDescription(/^That isn’t a date\. Type it like \d\d\/\d\d\/\d{4}\.$/);
    fireEvent.change(field, { target: { value: "11/30/2026" } });
    expect(field).not.toHaveAttribute("aria-invalid");
  });
});

describe("the calendar dialog (WAI-ARIA date picker)", () => {
  it("opens on the selected day, labelled, with the week from week_start", async () => {
    await renderPicker();
    const open = screen.getByRole("button", { name: "Choose date" });
    expect(open).toHaveAttribute("aria-haspopup", "dialog");
    await userEvent.click(open);
    const dialog = screen.getByRole("dialog", { name: "Choose date" });
    const grid = within(dialog).getByRole("grid", { name: "November 2026" });
    const headers = within(grid).getAllByRole("columnheader");
    expect(headers.map((h) => h.getAttribute("abbr"))).toEqual(["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]);
    const selected = within(grid).getByRole("gridcell", { name: "Friday, November 27, 2026" });
    expect(selected).toHaveAttribute("aria-selected", "true");
    expect(selected).toHaveFocus();
    expect(selected).toHaveAttribute("tabindex", "0");
    expect(within(dialog).getByRole("button", { name: "Next month" })).toBeInTheDocument();
  });

  it("moves with the arrows, PageUp/PageDown (Shift: a year), Home and End, and picks with Enter", async () => {
    const { onChange } = await renderPicker();
    const open = screen.getByRole("button", { name: "Choose date" });
    await userEvent.click(open);
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("gridcell", { name: "Saturday, November 28, 2026" })).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    expect(screen.getByRole("gridcell", { name: "Saturday, December 5, 2026" })).toHaveFocus();
    expect(screen.getByRole("grid", { name: "December 2026" })).toBeInTheDocument();
    await userEvent.keyboard("{ArrowUp}{ArrowLeft}");
    expect(screen.getByRole("gridcell", { name: "Friday, November 27, 2026" })).toHaveFocus();
    await userEvent.keyboard("{Home}");
    expect(screen.getByRole("gridcell", { name: "Monday, November 23, 2026" })).toHaveFocus();
    await userEvent.keyboard("{End}");
    expect(screen.getByRole("gridcell", { name: "Sunday, November 29, 2026" })).toHaveFocus();
    await userEvent.keyboard("{PageDown}");
    expect(screen.getByRole("gridcell", { name: "Tuesday, December 29, 2026" })).toHaveFocus();
    await userEvent.keyboard("{Shift>}{PageUp}{/Shift}");
    expect(screen.getByRole("gridcell", { name: "Monday, December 29, 2025" })).toHaveFocus();
    await userEvent.keyboard("{PageUp}");
    expect(screen.getByRole("gridcell", { name: "Saturday, November 29, 2025" })).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(onChange).toHaveBeenLastCalledWith("2025-11-29", "picked");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(open).toHaveFocus();
    expect(screen.getByRole("textbox", { name: "Due date" })).toHaveValue("11/29/2025");
  });

  it("closes on Escape without picking, and the month buttons change the month shown", async () => {
    const { onChange } = await renderPicker();
    await userEvent.click(screen.getByRole("button", { name: "Choose date" }));
    await userEvent.click(screen.getByRole("button", { name: "Previous year" }));
    expect(screen.getByRole("grid", { name: "November 2025" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Next month" }));
    await userEvent.click(screen.getByRole("button", { name: "Next year" }));
    expect(screen.getByRole("grid", { name: "December 2026" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Previous month" }));
    await userEvent.click(screen.getByRole("gridcell", { name: "Tuesday, November 3, 2026" }));
    expect(onChange).toHaveBeenLastCalledWith("2026-11-03", "picked");
    await userEvent.click(screen.getByRole("button", { name: "Choose date" }));
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("starts weeks on Sunday for a vault that says so, and marks today", async () => {
    await renderPicker({ value: null, weekStart: "sunday" });
    await userEvent.click(screen.getByRole("button", { name: "Choose date" }));
    const headers = screen.getAllByRole("columnheader");
    expect(headers[0]).toHaveAttribute("abbr", "Sunday");
    expect(document.querySelector('[aria-current="date"]')).toHaveFocus();
  });

  it("words the month and days in de-CH", async () => {
    await renderPicker({ locale: "de-CH", inline: true });
    // "November 2026" reads the same in English: wait for the German catalogue before reading the
    // grid (regression: the grid was read while the en-US words still showed, now and then).
    await screen.findByRole("button", { name: "Nächster Monat" });
    const grid = screen.getByRole("grid", { name: "November 2026" });
    expect(within(grid).getAllByRole("columnheader")[0]).toHaveAttribute("abbr", "Montag");
    expect(within(grid).getByRole("gridcell", { name: "Freitag, 27. November 2026" })).toHaveAttribute("aria-selected", "true");
    expect(screen.queryByRole("button", { name: "Datum wählen" })).toBeNull();
    expect(screen.getByRole("button", { name: "Nächster Monat" })).toBeInTheDocument();
  });

  it("inline, a click on a day picks it", async () => {
    const { onChange } = await renderPicker({ inline: true });
    await act(async () => {
      await userEvent.click(screen.getByRole("gridcell", { name: "Monday, November 30, 2026" }));
    });
    expect(onChange).toHaveBeenLastCalledWith("2026-11-30", "picked");
  });
});

describe("the inline grid and a typed date (R-3.6.14)", () => {
  function Controlled({ onInvalidChange }: { onInvalidChange: (invalid: boolean) => void }) {
    const [value, setValue] = useState<PlainDate | null>("2026-11-27" as PlainDate);
    return <DatePicker inline label="Due date" value={value} weekStart="monday" onChange={setValue} onInvalidChange={onInvalidChange} />;
  }

  /** An inline picker that keeps the date chosen; its field, and what it told about invalid text. */
  async function renderControlled() {
    const onInvalidChange = vi.fn<(invalid: boolean) => void>();
    render(
      <CoreProvider core={createFakeCore()}>
        <I18nProvider languages={["en-US"]}>
          <Controlled onInvalidChange={onInvalidChange} />
        </I18nProvider>
      </CoreProvider>,
    );
    await settle();
    return { onInvalidChange, field: screen.getByRole("textbox", { name: "Due date" }) };
  }

  it("shows the month of a date typed in the field, with the day selected", async () => {
    // Regression: the grid kept the month it opened on, so the chosen day was not in it.
    const { field, onInvalidChange } = await renderControlled();
    fireEvent.change(field, { target: { value: "03/15/2027" } });
    fireEvent.blur(field);
    const grid = screen.getByRole("grid", { name: "March 2027" });
    expect(within(grid).getByRole("gridcell", { name: "Monday, March 15, 2027" })).toHaveAttribute("aria-selected", "true");
    expect(onInvalidChange).not.toHaveBeenCalled();
  });

  it("tells the form while the field holds text that isn't a date", async () => {
    const { field, onInvalidChange } = await renderControlled();
    fireEvent.change(field, { target: { value: "soon" } });
    fireEvent.blur(field);
    expect(onInvalidChange).toHaveBeenLastCalledWith(true);
    fireEvent.change(field, { target: { value: "soo" } });
    expect(onInvalidChange).toHaveBeenLastCalledWith(false);
    expect(onInvalidChange).toHaveBeenCalledTimes(2);
  });
});
