// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.145: Settings → About says Allmend is free software under the GNU AGPL 3.0 or later and
// links to its source, the repository named in the crates' metadata, in every locale; on the
// desktop it opens the third-party licences the bundle carries.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import { LOCALES, type Locale } from "../../i18n/locales";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { REPOSITORY_URL } from "../../product";
import { createDemoCore } from "../../test/demoData";
import { createFakePlatform, ready, renderApp, type FakePlatform } from "../../test/render";

// Under jsdom `URL` is jsdom's, which `fileURLToPath` does not take, so the path is made from
// this file's own.
const APP = resolve(fileURLToPath(import.meta.url), "../../../..");
const catalogue = (locale: Locale): Record<string, string> =>
  JSON.parse(readFileSync(resolve(APP, "src/i18n/locales", `${locale}.json`), "utf8")) as Record<string, string>;

async function openSettings(platform: FakePlatform, languages = ["en-US"], settings = en["settings.title"]) {
  renderApp({ core: createDemoCore({ conflicts: false }), platform, languages });
  await ready();
  await userEvent.click(await screen.findByRole("link", { name: settings }));
  return screen.getByRole("region", { name: languages[0] === "de-DE" ? de["menu.about"] : en["menu.about"] });
}

describe("R-3.6.145: the licence line and the source link", () => {
  it("point to the repository the crates' and the app's metadata name", () => {
    const cargo = readFileSync(resolve(APP, "../Cargo.toml"), "utf8");
    const workspace = /^\[workspace\.package\]$([\s\S]*?)^\[/m.exec(cargo)?.[1] ?? "";
    expect(/^repository = "([^"]+)"$/m.exec(workspace)?.[1]).toBe(REPOSITORY_URL);
    const pkg = JSON.parse(readFileSync(resolve(APP, "package.json"), "utf8")) as { repository: { url: string } };
    expect(pkg.repository.url).toBe(`git+${REPOSITORY_URL}.git`);
  });

  it.each(LOCALES)("are written in %s: the licence named, the source and the notices", (locale) => {
    const messages = catalogue(locale);
    // The licence keeps its name in every language: the GNU AGPL, version 3.0 or later.
    expect(messages["about.licence"]).toContain("Allmend");
    expect(messages["about.licence"]).toContain("GNU AGPL 3.0");
    for (const key of ["about.source", "about.notices", "about.noticesInSettings", "about.noticesMissing"]) expect(messages[key]?.trim()).not.toBe("");
    // The About box's source line carries the address (R-3.6.145, app/src-tauri/src/menu.rs).
    expect(messages["about.sourceAt"]).toContain("{url}");
    expect(messages["about.noticesFailed"]).toContain("{reason}");
    // It points to Settings → About by the heading's own words.
    expect(messages["about.noticesInSettings"]).toContain(messages["menu.about"]);
    if (locale === "de-CH") expect(Object.values(messages).join("")).not.toContain("ß");
  });

  it("shows the licence and links to the source, opened in the system's browser", async () => {
    const platform = createFakePlatform();
    const about = await openSettings(platform);
    expect(within(about).getByText(en["about.licence"])).toBeInTheDocument();
    const source = within(about).getByRole("link", { name: en["about.source"] });
    expect(source).toHaveAttribute("href", REPOSITORY_URL);
    await userEvent.click(source);
    expect(platform.openedLinks).toEqual([REPOSITORY_URL]);
  });

  it("is in the UI's language", async () => {
    const about = await openSettings(createFakePlatform(), ["de-DE"], de["settings.title"]);
    expect(within(about).getByText(de["about.licence"])).toBeInTheDocument();
    expect(within(about).getByRole("link", { name: de["about.source"] })).toHaveAttribute("href", REPOSITORY_URL);
    expect(within(about).getByRole("button", { name: de["about.notices"] })).toBeInTheDocument();
  });
});

describe("R-3.6.145: the third-party licences", () => {
  it("open from Settings → About on the desktop", async () => {
    const platform = createFakePlatform();
    const about = await openSettings(platform);
    await userEvent.click(within(about).getByRole("button", { name: en["about.notices"] }));
    expect(platform.openedNotices).toBe(1);
  });

  it("are said to be missing from a build without them, and other failures say why", async () => {
    const platform = createFakePlatform();
    let refusal = new CoreError("notFound", "this build carries no third-party notices");
    const open = () => Promise.reject(refusal);
    const about = await openSettings({ ...platform, openThirdPartyNotices: open });
    await userEvent.click(within(about).getByRole("button", { name: en["about.notices"] }));
    expect(await screen.findByText(en["about.noticesMissing"])).toBeInTheDocument();
    refusal = new CoreError("io", "no app for text files");
    await userEvent.click(within(about).getByRole("button", { name: en["about.notices"] }));
    expect(await screen.findByText(en["about.noticesFailed"].replace("{reason}", en["error.io"]))).toBeInTheDocument();
  });

  it("are not offered on the web, which is not handed out as a bundle", async () => {
    const platform = createFakePlatform("web");
    expect(platform.openThirdPartyNotices).toBeUndefined();
    const about = await openSettings(platform);
    expect(within(about).getByText(en["about.licence"])).toBeInTheDocument();
    expect(within(about).queryByRole("button", { name: en["about.notices"] })).toBeNull();
  });
});
