// SPDX-License-Identifier: AGPL-3.0-or-later
import { render, screen } from "@testing-library/react";
import { IntlProvider } from "react-intl";
import { describe, expect, it } from "vitest";
import type { PlainDate } from "../../core/types";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-GB.json";
import { task } from "../../test/fakeCore";
import { ClosedChip } from "./TaskRowView";

const today = "2026-11-27" as PlainDate;

function chip(row: Parameters<typeof ClosedChip>[0]["row"], locale = "en-GB", messages: Record<string, string> = en) {
  const view = render(
    <IntlProvider locale={locale} messages={messages}>
      <ClosedChip row={row} today={today} />
    </IntlProvider>,
  );
  return view.container.textContent;
}

describe("R-3.1.46: when a task was closed, on the device's clock", () => {
  it("says the day and the stamped time, today, yesterday or the date", () => {
    expect(chip(task("a", { status: "done", done: today, done_time: "17:52" }))).toBe("Done today 17:52");
    expect(chip(task("b", { status: "done", done: "2026-11-26" as PlainDate, done_time: null }))).toBe("Done yesterday");
    expect(chip(task("c", { status: "cancelled", cancelled: "2026-11-20" as PlainDate, cancelled_time: "09:05" }))).toMatch(/^Cancelled Fri 20 Nov( 2026)? 09:05$/);
    expect(chip(task("d", { status: "done", done: today, done_time: "17:52" }), "de-DE", de)).toBe("Heute um 17:52 erledigt");
  });

  it("says only that a task is cancelled when it has no date, and nothing for an open task", () => {
    expect(chip(task("e", { status: "cancelled" }))).toBe(en["task.cancelled"]);
    expect(chip(task("f"))).toBe("");
    screen.getAllByText(en["task.cancelled"]);
  });
});
