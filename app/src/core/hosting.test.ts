// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.8.20, R-3.8.22: an invite link carries its server and token, and `GET /info`'s answer is
// checked at the boundary (docs/proposals/app-sync.md §3.16).
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { decodeServerInfo, inviteLink, parseInviteLink, takesAccounts } from "./hosting";

const token = fc.stringMatching(/^[0-9a-f]{64}$/).map((hex) => `vlt_inv_${hex}`);
const host = fc.domain();
const server = fc
  .record({ scheme: fc.constantFrom("https", "http"), host, port: fc.option(fc.integer({ min: 1, max: 65535 }), { nil: undefined }), path: fc.constantFrom("", "/sync", "/a/b") })
  .map(({ scheme, host: name, port, path }) => `${scheme}://${name}${port === undefined ? "" : `:${String(port)}`}${path}`);
const TOKEN = `vlt_inv_${"0a".repeat(32)}`;

describe("invite links (R-3.8.22)", () => {
  it("round-trips any server and token through the link the server makes", () => {
    fc.assert(
      fc.property(server, token, (s, t) => {
        expect(parseInviteLink(inviteLink(s, t))).toEqual({ server: s, token: t });
        // Pasted with the spaces a copy brings.
        expect(parseInviteLink(` ${inviteLink(`${s}/`, t)}\n`)).toEqual({ server: s, token: t });
      }),
    );
  });

  it("is the server's link exactly (crates/allmend-server/src/http/invites.rs invite_link)", () => {
    expect(inviteLink("https://sync.example.com", TOKEN)).toBe(`https://sync.example.com/#/settings?invite=${TOKEN}`);
  });

  it("takes nothing that isn't one: no other scheme, credentials, query, or a malformed token", () => {
    for (const text of [
      "",
      "https://sync.example.com",
      `https://sync.example.com/#/settings?invite=${TOKEN.slice(0, -1)}`,
      `https://sync.example.com/#/settings?invite=${TOKEN}x`,
      `https://sync.example.com/#/settings?invite=vlt_dev_${"0a".repeat(32)}`,
      `ftp://sync.example.com/#/settings?invite=${TOKEN}`,
      `https://me:pw@sync.example.com/#/settings?invite=${TOKEN}`,
      `https://sync.example.com/?x=1#/settings?invite=${TOKEN}`,
      `sync.example.com/#/settings?invite=${TOKEN}`,
      `https://sync example.com/#/settings?invite=${TOKEN}`,
    ]) {
      expect(parseInviteLink(text), text).toBeNull();
    }
    fc.assert(
      fc.property(fc.string(), (text) => {
        const link = parseInviteLink(text);
        if (link !== null) expect(text.trim()).toBe(inviteLink(link.server, link.token));
      }),
    );
  });
});

describe("GET /info (R-3.8.20)", () => {
  const INFO = { name: "Example", url: "https://sync.example.com", signup: "invite", sign_in: ["password"], limits: { vaults_per_account: 3, members_per_vault: null, file_bytes: 33554432 } };

  it("reads what the server offers, and whether it takes new accounts", () => {
    const info = decodeServerInfo(INFO);
    expect(info).toEqual({ name: "Example", url: "https://sync.example.com", signup: "invite", signIn: ["password"], vaultsPerAccount: 3, membersPerVault: null, storagePerAccount: null, fileBytes: 33554432 });
    expect(info !== null && takesAccounts(info)).toBe(false);
    for (const signup of ["open", "first-user"] as const) {
      const open = decodeServerInfo({ ...INFO, signup });
      expect(open !== null && takesAccounts(open)).toBe(true);
    }
  });

  it("R-3.8.21: reads the storage limit in bytes, none from a server that doesn't say", () => {
    const limited = decodeServerInfo({ ...INFO, limits: { ...INFO.limits, storage_per_account: 10737418240 } });
    expect(limited?.storagePerAccount).toBe(10737418240);
    expect(decodeServerInfo({ ...INFO, limits: { ...INFO.limits, storage_per_account: null } })?.storagePerAccount).toBeNull();
    expect(decodeServerInfo(INFO)?.storagePerAccount).toBeNull();
    fc.assert(
      fc.property(fc.option(fc.integer({ min: 1, max: Number.MAX_SAFE_INTEGER }), { nil: null }), (bytes) => {
        expect(decodeServerInfo({ ...INFO, limits: { ...INFO.limits, storage_per_account: bytes } })?.storagePerAccount).toBe(bytes);
      }),
    );
  });

  it("is null for an answer that isn't one", () => {
    for (const raw of [
      null,
      "x",
      {},
      { ...INFO, name: 1 },
      { ...INFO, signup: "closed" },
      { ...INFO, sign_in: "password" },
      { ...INFO, sign_in: [1] },
      { ...INFO, limits: null },
      { ...INFO, limits: { ...INFO.limits, vaults_per_account: 0 } },
      { ...INFO, limits: { ...INFO.limits, members_per_vault: 1.5 } },
      { ...INFO, limits: { ...INFO.limits, storage_per_account: 0 } },
      { ...INFO, limits: { ...INFO.limits, storage_per_account: "1 GB" } },
      { ...INFO, limits: { ...INFO.limits, storage_per_account: 2 ** 60 } },
      { ...INFO, limits: { ...INFO.limits, file_bytes: null } },
    ]) {
      expect(decodeServerInfo(raw)).toBeNull();
    }
    fc.assert(
      fc.property(fc.anything(), (raw) => {
        const info = decodeServerInfo(raw);
        if (info !== null) expect(["open", "first-user", "invite"]).toContain(info.signup);
      }),
    );
  });
});
