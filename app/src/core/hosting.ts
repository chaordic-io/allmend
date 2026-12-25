// SPDX-License-Identifier: AGPL-3.0-or-later
// What a sync server offers and how the app finds it (docs/proposals/app-sync.md §3.16): an
// invite link carries its server's address and the invite (R-3.8.22), and `GET /info` says what
// the server offers (R-3.8.20). Both are read here, at the boundary.
import { INVITE_TOKEN } from "../routing/routes";

/** An invite link taken apart: the server it is on, and the invite's token. */
export interface InviteLink {
  readonly server: string;
  readonly token: string;
}

/** The part of an invite link between the server's address and the token (R-3.8.22). */
const INVITE_PATH = "/#/settings?invite=";

/** The invite link the server makes for `token` on `server` (R-3.8.22). */
export function inviteLink(server: string, token: string): string {
  return `${server.replace(/\/+$/, "")}${INVITE_PATH}${token}`;
}

/**
 * An invite link's server and token, or null for anything else: an http(s) address with no
 * user, query or other fragment, then the invite's well-formed token.
 */
export function parseInviteLink(text: string): InviteLink | null {
  const trimmed = text.trim();
  const at = trimmed.indexOf(INVITE_PATH);
  if (at < 0) return null;
  const server = trimmed.slice(0, at);
  const token = trimmed.slice(at + INVITE_PATH.length);
  if (!INVITE_TOKEN.test(token)) return null;
  let url: URL;
  try {
    url = new URL(server);
  } catch {
    return null;
  }
  if ((url.protocol !== "https:" && url.protocol !== "http:") || url.username !== "" || url.password !== "" || url.search !== "" || url.hash !== "" || /[\s?#]/.test(server)) return null;
  return { server, token };
}

/** Who may create an account on a server now (R-3.8.20). */
export type SignupMode = "open" | "first-user" | "invite";

/** What a server offers (`GET /info`, R-3.8.20). */
export interface ServerInfo {
  readonly name: string;
  readonly url: string;
  readonly signup: SignupMode;
  readonly signIn: readonly string[];
  /** Null: no limit. */
  readonly vaultsPerAccount: number | null;
  readonly membersPerVault: number | null;
  /**
   * The bytes an account may store for the vaults it owns (R-3.8.21); null, also from a server
   * that doesn't say (older than the quota).
   */
  readonly storagePerAccount: number | null;
  readonly fileBytes: number;
}

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;
const isLimit = (v: unknown): v is number | null => v === null || (typeof v === "number" && Number.isSafeInteger(v) && v > 0);

/** `GET /info`'s answer checked; null when it isn't one (an older server, a proxy's page). */
export function decodeServerInfo(raw: unknown): ServerInfo | null {
  if (!isRecord(raw)) return null;
  const { name, url, signup, sign_in: signIn, limits } = raw;
  if (typeof name !== "string" || typeof url !== "string") return null;
  if (signup !== "open" && signup !== "first-user" && signup !== "invite") return null;
  if (!Array.isArray(signIn) || !signIn.every((m) => typeof m === "string")) return null;
  if (!isRecord(limits)) return null;
  const { vaults_per_account: vaults, members_per_vault: members, storage_per_account: storage = null, file_bytes: fileBytes } = limits;
  if (!isLimit(vaults) || !isLimit(members) || !isLimit(storage) || typeof fileBytes !== "number" || !Number.isSafeInteger(fileBytes) || fileBytes <= 0) return null;
  return { name, url, signup, signIn: [...signIn], vaultsPerAccount: vaults, membersPerVault: members, storagePerAccount: storage, fileBytes };
}

/** Whether a server takes new accounts now: the Create account button is offered only then. */
export function takesAccounts(info: ServerInfo): boolean {
  return info.signup !== "invite";
}
