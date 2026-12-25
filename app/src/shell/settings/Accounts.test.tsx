// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.169: Settings → Accounts in the desktop app (app-sync §3.1, §3.11; R-3.4.32, R-3.4.33),
// against the fake shell accounts (app/src/test/fakeAccounts.ts).
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import en from "../../i18n/locales/en-US.json";
import type { ServerInfo } from "../../core/hosting";
import { AccountsFailure, type CertificateProblem, type InviteOutcome } from "../../platform/accounts";
import { browserDeviceName } from "../../platform/webAccounts";
import { createDemoCore } from "../../test/demoData";
import { accountCalls, createFakeAccounts, signedIn, type FakeAccounts } from "../../test/fakeAccounts";
import { createFakePlatform, renderApp } from "../../test/render";

const SERVER = "https://sync.example.com";
const FINGERPRINT = "ab".repeat(32);
const INVITE = `vlt_inv_${"0a".repeat(32)}`;
const INFO: ServerInfo = { name: "Example", url: SERVER, signup: "invite", signIn: ["password"], vaultsPerAccount: null, membersPerVault: null, storagePerAccount: null, fileBytes: 1024 };

/** The accounts of the web app served by SERVER (R-3.12.8). */
function webAccounts(): FakeAccounts {
  const accounts = createFakeAccounts();
  Object.defineProperty(accounts, "fixedServer", { value: SERVER });
  return accounts;
}

async function openAccounts(accounts: FakeAccounts = createFakeAccounts()) {
  window.location.hash = "#/settings";
  const platform = createFakePlatform("desktop");
  platform.accounts = accounts;
  renderApp({ core: createDemoCore({ conflicts: false }), platform });
  const section = await screen.findByRole("region", { name: en["accounts.title"] });
  return { section, accounts, platform };
}

/** Accepting the invite joined the vault "Team". */
const JOINED: InviteOutcome = { joined: { id: "sv1", name: "Team", role: "editor" } };

/** Opens the web app at an invite link (R-3.8.22) and returns its Join dialog. */
async function openInvite(accounts: FakeAccounts) {
  window.location.hash = `#/settings?invite=${INVITE}`;
  const platform = createFakePlatform("desktop");
  platform.accounts = accounts;
  const { unmount } = renderApp({ core: createDemoCore({ conflicts: false }), platform });
  const join = await screen.findByRole("dialog", { name: en["accounts.join.title"] });
  return { join, unmount };
}

/** Types the email and password into the web app's sign-in (no address asked) and returns it. */
async function fillWebSignIn() {
  const signIn = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
  await userEvent.type(within(signIn).getByLabelText(en["accounts.email"]), "me@example.com");
  await userEvent.type(within(signIn).getByLabelText(en["accounts.password"]), "correct horse");
  return signIn;
}

/** Joins from the Join dialog shown again once signed in, and checks "Team" was joined. */
async function joinTeam() {
  const joining = await screen.findByRole("dialog", { name: en["accounts.join.title"] });
  await userEvent.click(await within(joining).findByRole("button", { name: en["accounts.join.action"] }));
  expect(await within(joining).findByRole("status")).toHaveTextContent(en["accounts.join.joined"].replace("{vault}", "Team"));
  return joining;
}

/** Closes the Join dialog and waits for it to go. */
async function closeJoin(joining: HTMLElement) {
  await userEvent.click(within(joining).getByRole("button", { name: en["accounts.join.close"] }));
  await waitFor(() => {
    expect(screen.queryByRole("dialog", { name: en["accounts.join.title"] })).toBeNull();
  });
}

/** Fills the sign-in dialog and presses `button`. */
async function signInWith(button: string, { server = SERVER, device = "" } = {}) {
  const dialog = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
  const address = within(dialog).getByLabelText(en["accounts.server"]);
  await userEvent.clear(address);
  await userEvent.type(address, server);
  await userEvent.type(within(dialog).getByLabelText(en["accounts.email"]), "me@example.com");
  await userEvent.type(within(dialog).getByLabelText(en["accounts.password"]), "correct horse");
  if (device !== "") await userEvent.type(within(dialog).getByLabelText(en["accounts.deviceName"]), device);
  await userEvent.click(within(dialog).getByRole("button", { name: button }));
  return dialog;
}

/** Signs in to a server whose certificate has `problem`, and returns the question asked about it. */
async function askedAbout(problem: CertificateProblem) {
  const accounts = createFakeAccounts();
  accounts.certificates.set(SERVER, problem);
  const { section } = await openAccounts(accounts);
  await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
  await signInWith(en["accounts.signIn"]);
  const ask = await screen.findByRole("dialog", { name: en["accounts.certificate.title"] });
  return { ask, section, accounts };
}

describe("R-3.6.169: Settings → Accounts", () => {
  it("comes first, above the vaults, and says when no server is signed in to", async () => {
    const { section } = await openAccounts();
    const headings = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(headings.slice(0, 2)).toEqual([en["accounts.title"], en["settings.vaults"]]);
    expect(await within(section).findByText(en["accounts.none"])).toBeInTheDocument();
    // The desktop app has accounts: the old "comes in a later version" section is gone.
    expect(screen.queryByText(en["settings.serverLater"])).toBeNull();
  });

  it("lists each server with the email and this device, the token-in-a-file warning, and the accepted certificate with Forget", async () => {
    const accounts = createFakeAccounts();
    accounts.accountsData = [{ ...signedIn(SERVER), storedIn: "file", certificate: FINGERPRINT }];
    const { section } = await openAccounts(accounts);
    const row = await within(section).findByRole("listitem", { name: SERVER });
    expect(row).toHaveTextContent("Signed in as me@example.com · this device: Laptop");
    expect(row).toHaveTextContent(en["accounts.inFile"]);
    expect(row).toHaveTextContent(FINGERPRINT);
    await userEvent.click(within(row).getByRole("button", { name: en["accounts.forgetCertificate"] }));
    expect(accountCalls(accounts, "forgetCertificate")).toEqual([{ server: SERVER }]);
    await waitFor(() => {
      expect(within(section).getByRole("listitem", { name: SERVER })).not.toHaveTextContent(FINGERPRINT);
    });
  });

  it("signs in with the server, email, password and device name, and lists the new sign-in", async () => {
    const { section, accounts } = await openAccounts();
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    await signInWith(en["accounts.signIn"], { device: "Work laptop" });
    // The password goes to the shell and is never recorded by the fake (nor kept by the page).
    expect(accountCalls(accounts, "signIn")).toEqual([{ server: SERVER, email: "me@example.com", deviceName: "Work laptop" }]);
    expect(screen.queryByRole("dialog")).toBeNull();
    const row = await within(section).findByRole("listitem", { name: SERVER });
    expect(row).toHaveTextContent("this device: Work laptop");
  });

  it("R-3.12.8: the web app signs in to the server that serves it, no address asked for", async () => {
    const accounts = createFakeAccounts();
    Object.defineProperty(accounts, "fixedServer", { value: SERVER });
    const { section } = await openAccounts(accounts);
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    const dialog = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
    expect(within(dialog).queryByLabelText(en["accounts.server"])).toBeNull();
    await userEvent.type(within(dialog).getByLabelText(en["accounts.email"]), "me@example.com");
    await userEvent.type(within(dialog).getByLabelText(en["accounts.password"]), "correct horse");
    await userEvent.click(within(dialog).getByRole("button", { name: en["accounts.signIn"] }));
    await waitFor(() => {
      expect(accountCalls(accounts, "signIn")).toEqual([{ server: SERVER, email: "me@example.com", deviceName: "" }]);
    });
  });

  it("R-3.12.8: on the web the server's row is the one way in, the device named after the browser, and a sign-out not told says when it will be", async () => {
    const accounts = createFakeAccounts();
    Object.defineProperty(accounts, "fixedServer", { value: SERVER });
    accounts.accountsData = [signedIn(SERVER)];
    accounts.serverTold = false;
    const { section } = await openAccounts(accounts);
    const row = await within(section).findByRole("listitem", { name: SERVER });
    // Signed in: no second sign-in, which would register this browser again as another device.
    expect(within(section).queryByRole("button", { name: en["accounts.signInToServer"] })).toBeNull();
    await userEvent.click(within(row).getByRole("button", { name: en["accounts.signOut"] }));
    expect(await within(section).findByText(en["accounts.signedOutNotToldBrowser"])).toBeInTheDocument();
    expect(within(section).queryByText(en["accounts.signedOutNotTold"])).toBeNull();
    // Signed out: still only the row's Sign in.
    await waitFor(() => {
      expect(within(section).getByRole("listitem", { name: SERVER })).toHaveTextContent(en["accounts.signedOut"]);
    });
    expect(within(section).queryByRole("button", { name: en["accounts.signInToServer"] })).toBeNull();
    await userEvent.click(within(within(section).getByRole("listitem", { name: SERVER })).getByRole("button", { name: en["accounts.signIn"] }));
    const dialog = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
    // The placeholder's example is the name the web app gives (webAccounts.browserDeviceName).
    const placeholder = within(dialog).getByLabelText(en["accounts.deviceName"]).getAttribute("placeholder") ?? "";
    expect(placeholder).toBe(en["accounts.deviceNameDefaultBrowser"]);
    expect(placeholder).toContain(browserDeviceName("Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0"));
  });

  it("says a wrong password in its own words and keeps the dialog open", async () => {
    const accounts = createFakeAccounts();
    accounts.failNext("signIn", new AccountsFailure("invalidCredentials", "invalid email or password"));
    const { section } = await openAccounts(accounts);
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    const dialog = await signInWith(en["accounts.signIn"]);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["accounts.error.invalidCredentials"]);
    expect(dialog).toBeInTheDocument();
  });

  it("R-3.6.10: an address without https:// reaches the shell on Sign in and is refused in the app's words, not the webview's", async () => {
    const accounts = createFakeAccounts();
    accounts.failNext("signIn", new AccountsFailure("invalidAddress", "not a server address", { field: "server" }));
    const { section } = await openAccounts(accounts);
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    const dialog = await signInWith(en["accounts.signIn"], { server: "sync.example.com" });
    // The browser's own validation is off, so the shell's code decides, as it does for Create account.
    expect(dialog.querySelector("form")).toHaveAttribute("novalidate");
    expect(accountCalls(accounts, "signIn")).toEqual([{ server: "sync.example.com", email: "me@example.com", deviceName: "" }]);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["accounts.error.invalidAddress"]);
    expect(within(dialog).getByLabelText(en["accounts.server"])).toHaveAttribute("aria-invalid", "true");
  });

  it("R-3.4.33: a certificate the server no longer shows can't be accepted: the refusal is said and nothing is signed in", async () => {
    const { ask, accounts } = await askedAbout({ kind: "selfSigned", fingerprint: FINGERPRINT });
    const changed: CertificateProblem = { kind: "changed", pinned: FINGERPRINT, presented: "cd".repeat(32) };
    accounts.failNext("acceptCertificate", new AccountsFailure("certificate", "the server shows another certificate", { field: "server", certificate: changed }));
    await userEvent.click(within(ask).getByRole("button", { name: en["accounts.certificate.accept"] }));
    const dialog = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["accounts.certificate.changed"]);
    expect(accountCalls(accounts, "acceptCertificate")).toEqual([{ server: SERVER, fingerprint: FINGERPRINT }]);
    expect(accountCalls(accounts, "signIn")).toHaveLength(1);
  });

  it("R-3.4.33: a self-signed certificate is shown with its fingerprint, and the sign-in goes on only once it is accepted", async () => {
    const { ask, section, accounts } = await askedAbout({ kind: "selfSigned", fingerprint: FINGERPRINT });
    expect(ask).toHaveTextContent(`${SERVER} uses a self-signed certificate`);
    expect(ask).toHaveTextContent(FINGERPRINT);
    expect(accountCalls(accounts, "acceptCertificate")).toEqual([]);
    await userEvent.click(within(ask).getByRole("button", { name: en["accounts.certificate.accept"] }));
    expect(accountCalls(accounts, "acceptCertificate")).toEqual([{ server: SERVER, fingerprint: FINGERPRINT }]);
    await within(section).findByRole("listitem", { name: SERVER });
    expect(accountCalls(accounts, "signIn")).toHaveLength(2);
  });

  it("R-3.4.33: a changed certificate shows both fingerprints; Cancel sends nothing more", async () => {
    const before = "cd".repeat(32);
    const { ask, accounts } = await askedAbout({ kind: "changed", pinned: before, presented: FINGERPRINT });
    expect(ask).toHaveTextContent(before);
    expect(ask).toHaveTextContent(FINGERPRINT);
    await userEvent.click(within(ask).getByRole("button", { name: en["accounts.cancel"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(accountCalls(accounts, "acceptCertificate")).toEqual([]);
  });

  it("R-3.4.33: an expired certificate is refused with what is wrong, and nothing can be accepted", async () => {
    const accounts = createFakeAccounts();
    accounts.certificates.set(SERVER, { kind: "expired", fingerprint: FINGERPRINT });
    const { section } = await openAccounts(accounts);
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    const dialog = await signInWith(en["accounts.signIn"]);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["accounts.certificate.expired"]);
    expect(screen.queryByRole("button", { name: en["accounts.certificate.accept"] })).toBeNull();
  });

  it("creates an account; a server that takes no more offers only signing in", async () => {
    const accounts = createFakeAccounts();
    accounts.failNext("signUp", new AccountsFailure("signupClosed", "sign-ups are closed"));
    const { section } = await openAccounts(accounts);
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    const dialog = await signInWith(en["accounts.createAccount"]);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["accounts.error.signupClosed"]);
    expect(within(dialog).queryByRole("button", { name: en["accounts.createAccount"] })).toBeNull();
    await userEvent.click(within(dialog).getByRole("button", { name: en["accounts.signIn"] }));
    await within(section).findByRole("listitem", { name: SERVER });
    expect(accountCalls(accounts, "signUp")).toHaveLength(1);
    expect(accountCalls(accounts, "signIn")).toHaveLength(1);
  });

  it("lists the devices with this one marked, revokes another, and signs out this one instead of revoking it", async () => {
    const accounts = createFakeAccounts();
    accounts.accountsData = [signedIn(SERVER)];
    accounts.devicesData.set(SERVER, [
      { id: "d-Laptop", name: "Laptop", createdAt: "2026-12-01T10:00:00Z", lastUsedAt: "2026-12-22T08:00:00Z", current: true },
      { id: "d-Phone", name: "Phone", createdAt: "2026-12-02T10:00:00Z", lastUsedAt: null, current: false },
    ]);
    const { section } = await openAccounts(accounts);
    const row = await within(section).findByRole("listitem", { name: SERVER });
    await userEvent.click(within(row).getByRole("button", { name: en["accounts.devices"] }));
    const devices = await within(row).findByRole("list", { name: `Devices signed in to ${SERVER}` });
    expect(within(devices).getByRole("listitem", { name: "Laptop" })).toHaveTextContent(en["accounts.thisDevice"]);
    const phone = within(devices).getByRole("listitem", { name: "Phone" });
    expect(phone).toHaveTextContent(en["accounts.neverUsed"]);
    await userEvent.click(within(phone).getByRole("button", { name: "Revoke Phone" }));
    expect(accountCalls(accounts, "revokeDevice")).toEqual([{ server: SERVER, deviceId: "d-Phone" }]);
    await waitFor(() => {
      expect(within(devices).queryByRole("listitem", { name: "Phone" })).toBeNull();
    });
    await userEvent.click(within(within(devices).getByRole("listitem", { name: "Laptop" })).getByRole("button", { name: en["accounts.signOut"] }));
    await waitFor(() => {
      expect(within(section).getByRole("listitem", { name: SERVER })).toHaveTextContent(en["accounts.signedOut"]);
    });
  });

  it("signs out, and says so when the server couldn't be told", async () => {
    const accounts = createFakeAccounts();
    accounts.accountsData = [signedIn(SERVER)];
    accounts.serverTold = false;
    const { section } = await openAccounts(accounts);
    const row = await within(section).findByRole("listitem", { name: SERVER });
    await userEvent.click(within(row).getByRole("button", { name: en["accounts.signOut"] }));
    expect(accountCalls(accounts, "signOut")).toEqual([{ server: SERVER }]);
    expect(await within(section).findByText(en["accounts.signedOutNotTold"])).toBeInTheDocument();
    expect(within(section).getByRole("listitem", { name: SERVER })).toHaveTextContent(en["accounts.signedOut"]);
    // Signed out, the row offers signing in again, with the server filled in.
    await userEvent.click(within(within(section).getByRole("listitem", { name: SERVER })).getByRole("button", { name: en["accounts.signIn"] }));
    const dialog = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
    expect(within(dialog).getByLabelText(en["accounts.server"])).toHaveValue(SERVER);
  });

  it("R-3.6.173: takes an invite link for the address and signs in to the link's server", async () => {
    const { section, accounts } = await openAccounts();
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    const dialog = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
    // Without a hosted server configured there are no doors: the address is asked at once.
    expect(within(dialog).queryByRole("button", { name: en["accounts.door.own"] })).toBeNull();
    expect(within(dialog).getByLabelText(en["accounts.server"])).toHaveAccessibleDescription(en["accounts.serverHint"]);
    await signInWith(en["accounts.signIn"], { server: `${SERVER}/#/settings?invite=${INVITE}` });
    await waitFor(() => {
      expect(accountCalls(accounts, "signIn")).toEqual([{ server: SERVER, email: "me@example.com", deviceName: "" }]);
    });
  });

  it("R-3.8.20: on the web a server that takes no new accounts offers only signing in, from the start", async () => {
    const accounts = webAccounts();
    accounts.info = () => Promise.resolve(INFO);
    const { section } = await openAccounts(accounts);
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    const dialog = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
    await waitFor(() => {
      expect(within(dialog).queryByRole("button", { name: en["accounts.createAccount"] })).toBeNull();
    });
    accounts.info = () => Promise.resolve({ ...INFO, signup: "open" });
    await userEvent.click(within(dialog).getByRole("button", { name: en["accounts.cancel"] }));
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    const again = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
    expect(await within(again).findByRole("button", { name: en["accounts.createAccount"] })).toBeInTheDocument();
  });

  it("R-3.6.174: on the web an invite link asks to sign in first, then joins its vault and leaves the address", async () => {
    const accounts = webAccounts();
    const accepted: string[] = [];
    accounts.acceptInvite = (_server, token) => {
      accepted.push(token);
      return Promise.resolve(JOINED);
    };
    const { join } = await openInvite(accounts);
    expect(join).toHaveTextContent(en["accounts.join.signInFirst"]);
    expect(within(join).queryByRole("button", { name: en["accounts.join.action"] })).toBeNull();
    await userEvent.click(within(join).getByRole("button", { name: en["accounts.signIn"] }));
    const signIn = await fillWebSignIn();
    await userEvent.click(within(signIn).getByRole("button", { name: en["accounts.signIn"] }));
    // Signed in, the same invite is offered again, now to join.
    const joining = await joinTeam();
    expect(accepted).toEqual([INVITE]);
    await userEvent.click(within(joining).getByRole("button", { name: en["accounts.join.close"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: en["accounts.join.title"] })).toBeNull();
    });
    // The token is gone from the address, so Back never offers it again.
    expect(window.location.hash).toBe("#/settings");
  });

  it("R-3.6.174: says why an invite can't be used", async () => {
    for (const [refused, key] of [
      ["expired", "accounts.join.expired"],
      ["notFound", "accounts.join.notFound"],
      ["wrongAccount", "accounts.join.wrongAccount"],
      ["alreadyMember", "accounts.join.alreadyMember"],
      ["quota", "accounts.join.quota"],
    ] as const) {
      const accounts = webAccounts();
      accounts.accountsData = [signedIn(SERVER)];
      accounts.acceptInvite = () => Promise.resolve({ refused });
      const { join, unmount } = await openInvite(accounts);
      await userEvent.click(within(join).getByRole("button", { name: en["accounts.join.action"] }));
      expect(await within(join).findByRole("alert")).toHaveTextContent(en[key]);
      unmount();
    }
  });

  it("R-3.6.174: an invite for another address offers Sign out there, and the same invite then joins as the invited address", async () => {
    const accounts = webAccounts();
    accounts.accountsData = [signedIn(SERVER, "other@example.com")];
    const accepted: string[] = [];
    accounts.acceptInvite = (_server, token) => {
      accepted.push(token);
      const invited = accounts.accountsData.some((a) => a.signedIn && a.email === "me@example.com");
      return Promise.resolve(invited ? JOINED : { refused: "wrongAccount" });
    };
    const { join } = await openInvite(accounts);
    await userEvent.click(within(join).getByRole("button", { name: en["accounts.join.action"] }));
    expect(await within(join).findByRole("alert")).toHaveTextContent(en["accounts.join.wrongAccount"]);
    await userEvent.click(within(join).getByRole("button", { name: en["accounts.signOut"] }));
    expect(accountCalls(accounts, "signOut")).toEqual([{ server: SERVER }]);
    // Signed out, the same invite asks to sign in; the token stays in the address.
    const signedOut = await screen.findByRole("dialog", { name: en["accounts.join.title"] });
    expect(await within(signedOut).findByText(en["accounts.join.signInFirst"])).toBeInTheDocument();
    expect(window.location.hash).toBe(`#/settings?invite=${INVITE}`);
    await userEvent.click(within(signedOut).getByRole("button", { name: en["accounts.signIn"] }));
    const signIn = await fillWebSignIn();
    await userEvent.click(within(signIn).getByRole("button", { name: en["accounts.signIn"] }));
    await joinTeam();
    expect(accepted).toEqual([INVITE, INVITE]);
  });

  it("R-3.8.2 (assumed 2026-12-22): reached from an invite, the sign-in offers Create account on a server that takes no new accounts, and sends the invite with it", async () => {
    const accounts = webAccounts();
    accounts.info = () => Promise.resolve(INFO);
    accounts.acceptInvite = () => Promise.resolve(JOINED);
    const { join } = await openInvite(accounts);
    await userEvent.click(within(join).getByRole("button", { name: en["accounts.signIn"] }));
    const signIn = await fillWebSignIn();
    await userEvent.click(await within(signIn).findByRole("button", { name: en["accounts.createAccount"] }));
    await waitFor(() => {
      expect(accountCalls(accounts, "signUp")).toEqual([{ server: SERVER, email: "me@example.com", deviceName: "", invite: INVITE }]);
    });
    // Signed up and in, the same invite joins.
    await joinTeam();
  });

  it("R-3.8.22: on the desktop an email address or a domain finds its server, and signs in there; a domain that names none is said", async () => {
    const { section, accounts } = await openAccounts();
    const looked: string[] = [];
    accounts.findServer = (text) => {
      looked.push(text);
      return text === "nobody.example" ? Promise.reject(new AccountsFailure("invalidAddress", "no server", { field: "server" })) : Promise.resolve(SERVER);
    };
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    // A domain that names no server is said as an address that won't do, and nothing is signed in.
    const dialog = await signInWith(en["accounts.signIn"], { server: "nobody.example" });
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["accounts.error.invalidAddress"]);
    const address = within(dialog).getByLabelText(en["accounts.server"]);
    expect(address).toHaveAttribute("aria-invalid", "true");
    expect(address).toHaveValue("nobody.example");
    expect(accountCalls(accounts, "signIn")).toEqual([]);
    await userEvent.clear(address);
    await userEvent.type(address, " ann@example.com ");
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(looked).toEqual(["nobody.example", "ann@example.com"]);
    });
    expect(await within(section).findByRole("listitem", { name: SERVER })).toBeInTheDocument();
    expect(accountCalls(accounts, "signIn")).toEqual([{ server: SERVER, email: "me@example.com", deviceName: "" }]);
  });

  it("R-3.8.22: an address is signed in to as it is, never looked up", async () => {
    const { section, accounts } = await openAccounts();
    const looked: string[] = [];
    accounts.findServer = (text) => {
      looked.push(text);
      return Promise.resolve(SERVER);
    };
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    await signInWith(en["accounts.signIn"], { server: SERVER });
    expect(await within(section).findByRole("listitem", { name: SERVER })).toBeInTheDocument();
    expect(looked).toEqual([]);
  });

  it("R-3.8.22: a server found from an email address is shown in the field, so trying again asks it, not the domain", async () => {
    const { section, accounts } = await openAccounts();
    accounts.findServer = () => Promise.resolve(SERVER);
    accounts.signIn = () => Promise.reject(new AccountsFailure("invalidCredentials"));
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    const dialog = await signInWith(en["accounts.signIn"], { server: "ann@example.com" });
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["accounts.error.invalidCredentials"]);
    expect(within(dialog).getByLabelText(en["accounts.server"])).toHaveValue(SERVER);
  });

  it("R-3.6.174: on the desktop an invite link for the address signs in to its server, then joins its vault there", async () => {
    const { section, accounts } = await openAccounts();
    const accepted: string[][] = [];
    accounts.acceptInvite = (server, token) => {
      accepted.push([server, token]);
      return Promise.resolve(JOINED);
    };
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    await signInWith(en["accounts.signIn"], { server: `${SERVER}/#/settings?invite=${INVITE}` });
    await closeJoin(await joinTeam());
    expect(accepted).toEqual([[SERVER, INVITE]]);
    expect(accountCalls(accounts, "signIn")).toEqual([{ server: SERVER, email: "me@example.com", deviceName: "" }]);
    expect(screen.queryByText(en["accounts.inviteInBrowser"])).toBeNull();
  });

  it("R-3.8.2 (assumed 2026-12-22): on the desktop Create account with an invite link sends its invite, and the vault is joined", async () => {
    const { section, accounts } = await openAccounts();
    accounts.acceptInvite = () => Promise.resolve(JOINED);
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    await signInWith(en["accounts.createAccount"], { server: `${SERVER}/#/settings?invite=${INVITE}` });
    await waitFor(() => {
      expect(accountCalls(accounts, "signUp")).toEqual([{ server: SERVER, email: "me@example.com", deviceName: "", invite: INVITE }]);
    });
    await joinTeam();
  });

  it("R-3.6.174: on the desktop an invite for another address offers Sign out, and Sign in again comes back to the same invite", async () => {
    const { section, accounts } = await openAccounts();
    const accepted: string[] = [];
    accounts.acceptInvite = (_server, token) => {
      accepted.push(token);
      return Promise.resolve(accepted.length === 1 ? { refused: "wrongAccount" } : JOINED);
    };
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    await signInWith(en["accounts.signIn"], { server: `${SERVER}/#/settings?invite=${INVITE}` });
    const join = await screen.findByRole("dialog", { name: en["accounts.join.title"] });
    await userEvent.click(await within(join).findByRole("button", { name: en["accounts.join.action"] }));
    expect(await within(join).findByRole("alert")).toHaveTextContent(en["accounts.join.wrongAccount"]);
    await userEvent.click(within(join).getByRole("button", { name: en["accounts.signOut"] }));
    const signedOut = await screen.findByRole("dialog", { name: en["accounts.join.title"] });
    await userEvent.click(await within(signedOut).findByRole("button", { name: en["accounts.signIn"] }));
    // The sign-in is for the invite's server, its address given.
    const signIn = await screen.findByRole("dialog", { name: en["accounts.signInTitle"] });
    expect(within(signIn).getByLabelText(en["accounts.server"])).toHaveValue(SERVER);
    await userEvent.type(within(signIn).getByLabelText(en["accounts.email"]), "me@example.com");
    await userEvent.type(within(signIn).getByLabelText(en["accounts.password"]), "correct horse");
    await userEvent.click(within(signIn).getByRole("button", { name: en["accounts.signIn"] }));
    await joinTeam();
    expect(accepted).toEqual([INVITE, INVITE]);
  });

  // Was "on the desktop": the desktop app joins by itself since task app-sync/20 (R-3.6.173,
  // R-3.6.174); a platform that can't still says to open the link in a browser.
  it("R-3.6.173 (assumed 2026-12-22): signed in with an invite link where the app can't join by itself, it says the vault is joined by opening the link in a browser", async () => {
    const { section, accounts } = await openAccounts();
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    await signInWith(en["accounts.signIn"], { server: `${SERVER}/#/settings?invite=${INVITE}` });
    const note = await screen.findByText(en["accounts.inviteInBrowser"]);
    expect(note).toHaveAttribute("role", "status");
    expect(accountCalls(accounts, "signIn")).toEqual([{ server: SERVER, email: "me@example.com", deviceName: "" }]);
    const signedInDialog = screen.getByRole("dialog", { name: en["accounts.signInTitle"] });
    await userEvent.click(within(signedInDialog).getByRole("button", { name: en["accounts.join.close"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: en["accounts.signInTitle"] })).toBeNull();
    });
    expect(await within(section).findByRole("listitem", { name: SERVER })).toBeInTheDocument();
    // A plain address says nothing about invites.
    await userEvent.click(within(section).getByRole("button", { name: en["accounts.signInToServer"] }));
    await signInWith(en["accounts.signIn"], { server: "https://other.example.com" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: en["accounts.signInTitle"] })).toBeNull();
    });
    expect(screen.queryByText(en["accounts.inviteInBrowser"])).toBeNull();
  });

  it("R-3.6.174: an invite link opens nothing where the app can't join by itself (the desktop app)", async () => {
    window.location.hash = `#/settings?invite=${INVITE}`;
    const platform = createFakePlatform("desktop");
    platform.accounts = createFakeAccounts();
    renderApp({ core: createDemoCore({ conflicts: false }), platform });
    await screen.findByRole("region", { name: en["accounts.title"] });
    expect(screen.queryByRole("dialog", { name: en["accounts.join.title"] })).toBeNull();
  });

  it("is not on the web, which says sync comes later (app-sync step 9 brings its own sign-in)", async () => {
    window.location.hash = "#/settings";
    renderApp({ core: createDemoCore({ conflicts: false }), platform: createFakePlatform("web") });
    expect(await screen.findByText(en["settings.serverLater"])).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: en["accounts.title"] })).toBeNull();
  });
});
