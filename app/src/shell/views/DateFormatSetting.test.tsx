// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.7, R-3.6.25: the date format setting in Settings
// (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createIntl } from "react-intl";
import { afterEach, describe, expect, it } from "vitest";
import { DATE_FORMAT_STORAGE_KEY } from "../../i18n/dateFormat";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { present, ready, renderApp } from "../../test/render";
import { formatDue } from "../format";
import { localDate } from "../tasks/dates";

afterEach(() => {
  window.localStorage.clear();
  window.location.hash = "";
});

const select = () => screen.getByRole("combobox", { name: en["dateFormat.label"] });

async function openSettings(languages?: string[]) {
  window.location.hash = "#/settings";
  const core = createDemoCore({ conflicts: false });
  const view = renderApp({ core, ...(languages === undefined ? {} : { languages }) });
  await ready();
  return view;
}

/** Today in digits, as each option shows it. */
function today(order: "dmy" | "mdy" | "ymd", separator: string): string {
  const [y, m, d] = localDate(new Date()).split("-");
  const by: Record<string, string | undefined> = { d, m, y };
  return order
    .split("")
    .map((part) => by[part])
    .join(separator);
}

describe("R-3.6.25: Settings offers the date format", () => {
  it("lists Follow language and the four fixed formats, each with today's date", async () => {
    await openSettings();
    const options = within(select()).getAllByRole("option").map((o) => o.textContent);
    expect(options).toEqual([
      `Follow language (${today("mdy", "/")})`,
      `${today("dmy", ".")} (day, month, year)`,
      `${today("dmy", "/")} (day, month, year)`,
      `${today("mdy", "/")} (month, day, year)`,
      `${today("ymd", "-")} (year, month, day)`,
    ]);
    expect(select()).toHaveValue("language");
  });

  it("shows the examples of de-CH when the UI is in de-CH", async () => {
    await openSettings(["de-CH"]);
    const field = await screen.findByRole("combobox", { name: "Datumsformat" });
    expect(within(field).getAllByRole("option")[0]).toHaveTextContent(`Wie die Sprache (${today("dmy", ".")})`);
  });

  it("is remembered on the device and applies at once to the dates shown", async () => {
    const { core, unmount } = await openSettings();
    await userEvent.selectOptions(select(), "ymd");
    expect(window.localStorage.getItem(DATE_FORMAT_STORAGE_KEY)).toBe("ymd");
    // A task list's due chips follow without a restart.
    await userEvent.click(screen.getByRole("link", { name: en["nav.today"] }));
    const row = present(core.data.tasks["today"]?.find((r) => r.due !== null));
    const intl = createIntl({ locale: "en-US", messages: {} });
    const chip = formatDue(intl, present(row.due), row.due_time, "ymd");
    expect(chip).toContain(present(row.due));
    expect(await screen.findAllByText(chip)).not.toHaveLength(0);
    unmount();
    await openSettings();
    expect(select()).toHaveValue("ymd");
  });

  it("sends its order to quick capture's preview and save (date_order)", async () => {
    window.localStorage.setItem(DATE_FORMAT_STORAGE_KEY, "dmy-dot");
    const { core } = await openSettings();
    await userEvent.keyboard("q");
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(present(within(dialog).getAllByRole("combobox")[0]), "Pay rent 1.12.");
    await waitFor(() => {
      expect(core.previews.at(-1)?.dateOrder).toBe("dmy");
    });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.captured.at(-1)?.date_order).toBe("dmy");
    });
  });
});
