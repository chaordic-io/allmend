// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.173: with a hosted server configured, a new sign-in offers two doors, the hosted server
// by its name and "Your own server" (docs/proposals/app-sync.md §3.16, §Q17 (a)). The
// configuration is the product's; here it names a hosted server, as a build with one would.
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import en from "../../i18n/locales/en-US.json";
import type * as Product from "../../product";
import { createDemoCore } from "../../test/demoData";
import { accountCalls, createFakeAccounts, signedIn } from "../../test/fakeAccounts";
import { createFakePlatform, renderApp } from "../../test/render";

const CLOUD = vi.hoisted(() => ({ name: "Example Cloud", server: "https://cloud.example.com" }));

vi.mock("../../product", async (original) => ({ ...(await original<typeof Product>()), CLOUD }));

async function openSignIn(fixedServer?: string) {
  window.location.hash = "#/settings";
  const accounts = createFakeAccounts();
  if (fixedServer !== undefined) Object.defineProperty(accounts, "fixedServer", { value: fixedServer });
  const platform = createFakePlatform("desktop");
  platform.accounts = accounts;
  renderApp({ core: createDemoCore({ conflicts: false }), platform });
  const section = await screen.findByRole("region", { name: en["accounts.title"] });
  await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
  return { accounts, section, dialog: await screen.findByRole("dialog", { name: en["accounts.signInTitle"] }) };
}

async function signIn(dialog: HTMLElement) {
  await userEvent.type(within(dialog).getByLabelText(en["accounts.email"]), "me@example.com");
  await userEvent.type(within(dialog).getByLabelText(en["accounts.password"]), "correct horse");
  await userEvent.click(within(dialog).getByRole("button", { name: en["accounts.signIn"] }));
}

describe("R-3.6.173: the two doors on sign-in", () => {
  it("the hosted door signs in to the configured server, named and with no address to type", async () => {
    const { accounts, dialog } = await openSignIn();
    expect(dialog).toHaveTextContent(en["accounts.door.choose"]);
    await userEvent.click(within(dialog).getByRole("button", { name: CLOUD.name }));
    expect(within(dialog).queryByLabelText(en["accounts.server"])).toBeNull();
    expect(dialog).toHaveTextContent(en["sync.server"].replace("{server}", CLOUD.name));
    await signIn(dialog);
    await waitFor(() => {
      expect(accountCalls(accounts, "signIn")).toEqual([{ server: CLOUD.server, email: "me@example.com", deviceName: "" }]);
    });
  });

  it("'Your own server' asks for an address, as the sign-in does without a hosted server", async () => {
    const { accounts, dialog } = await openSignIn();
    await userEvent.click(within(dialog).getByRole("button", { name: en["accounts.door.own"] }));
    await userEvent.type(within(dialog).getByLabelText(en["accounts.server"]), "https://own.example.org");
    await signIn(dialog);
    await waitFor(() => {
      expect(accountCalls(accounts, "signIn")).toEqual([{ server: "https://own.example.org", email: "me@example.com", deviceName: "" }]);
    });
  });

  it("Cancel on the doors sends nothing", async () => {
    const { accounts, dialog } = await openSignIn();
    await userEvent.click(within(dialog).getByRole("button", { name: en["accounts.cancel"] }));
    expect(screen.queryByRole("dialog", { name: en["accounts.signInTitle"] })).toBeNull();
    expect(accountCalls(accounts, "signIn")).toEqual([]);
  });

  it("no doors where the server is known: the web app's own, or a server's row signing in again", async () => {
    const web = await openSignIn("https://sync.example.com");
    expect(within(web.dialog).queryByRole("button", { name: CLOUD.name })).toBeNull();
    expect(within(web.dialog).getByLabelText(en["accounts.email"])).toBeInTheDocument();
  });

  it("a signed-out server's Sign in goes straight to its address", async () => {
    window.location.hash = "#/settings";
    const accounts = createFakeAccounts();
    accounts.accountsData = [{ ...signedIn("https://own.example.org"), signedIn: false }];
    const platform = createFakePlatform("desktop");
    platform.accounts = accounts;
    renderApp({ core: createDemoCore({ conflicts: false }), platform });
    const row = await screen.findByRole("listitem", { name: "https://own.example.org" });
    await userEvent.click(within(row).getByRole("button", { name: en["accounts.signIn"] }));
    const dialog = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
    expect(within(dialog).queryByRole("button", { name: CLOUD.name })).toBeNull();
    expect(within(dialog).getByLabelText(en["accounts.server"])).toHaveValue("https://own.example.org");
  });
});
