// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.10: an account or sync command's refusal is worded by its code, a refused field's by the
// field, a refused certificate's by what is wrong with it.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import en from "../../i18n/locales/en-US.json";
import { ACCOUNTS_ERROR_CODES, AccountsFailure } from "../../platform/accounts";
import { accountsErrorKey } from "./accountErrors";

describe("accountsErrorKey", () => {
  it("words a refused field by the field, and a refusal about no known field as the server's refusal", () => {
    const refused = (field?: string) => accountsErrorKey(new AccountsFailure("refused", "no", field === undefined ? {} : { field }));
    expect(refused("email")).toBe("accounts.error.refusedEmail");
    expect(refused("password")).toBe("accounts.error.refusedPassword");
    expect(refused("deviceName")).toBe("accounts.error.refusedDeviceName");
    expect(refused("server")).toBe("accounts.error.refused");
    expect(refused()).toBe("accounts.error.refused");
  });

  it("words a refused certificate by what is wrong with it, and one without the problem by its code", () => {
    expect(accountsErrorKey(new AccountsFailure("certificate", "x", { certificate: { kind: "expired", fingerprint: "ab" } }))).toBe("accounts.certificate.expired");
    expect(accountsErrorKey(new AccountsFailure("certificate", "x", { certificate: { kind: "changed", pinned: "a", presented: "b" } }))).toBe("accounts.certificate.changed");
    expect(accountsErrorKey(new AccountsFailure("certificate"))).toBe("accounts.error.certificate");
  });

  it("words every other code by the code, each with a message of its own", () => {
    fc.assert(
      fc.property(fc.constantFrom(...ACCOUNTS_ERROR_CODES.filter((code) => code !== "certificate")), fc.constantFrom("email", "server", undefined), (code, field) => {
        const key = accountsErrorKey(new AccountsFailure(code, "m", field === undefined ? {} : { field }));
        expect(key in en).toBe(true);
        if (code !== "refused") expect(key).toBe(`accounts.error.${code}`);
      }),
    );
  });

  it("R-3.8.21: a server's quota is worded as a limit of the account, never as trying again", () => {
    expect(accountsErrorKey(new AccountsFailure("refused", "m", { field: "quota" }))).toBe("accounts.error.quota");
  });

  it("regression (review app-ui-core#1): the vault's own files failing is never worded as the sign-in in the keychain", () => {
    const vaultFiles = en[accountsErrorKey(new AccountsFailure("vaultIo"))];
    expect(vaultFiles).not.toBe(en["accounts.error.io"]);
    expect(vaultFiles).not.toMatch(/keychain|sign-in/iu);
    expect(vaultFiles).toMatch(/vault’s files/u);
  });
});
