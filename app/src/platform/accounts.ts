// SPDX-License-Identifier: AGPL-3.0-or-later
// Accounts on sync servers and vaults on them (R-3.4.32 to R-3.4.34; docs/proposals/app-sync.md
// §3.1, §3.2): what the desktop shell's account and sync commands answer
// (app/src-tauri/src/accounts/, app/src-tauri/src/sync/), checked at the boundary. Every server
// request runs in the shell; the page only asks it.
import { decodeServerInfo, type ServerInfo } from "../core/hosting";
import type { NewVault } from "../core/types";

/** Where a sign-in's token is kept (accounts `TokenPlace`): the file earns a warning in Accounts. */
export type TokenPlace = "keychain" | "file";

/** A server in Settings → Accounts (accounts `AccountView`). */
export interface AccountView {
  readonly server: string;
  readonly email: string | null;
  readonly deviceId: string | null;
  readonly deviceName: string | null;
  readonly signedIn: boolean;
  readonly storedIn: TokenPlace | null;
  /** The fingerprint of the self-signed certificate accepted for the server (R-3.4.33). */
  readonly certificate: string | null;
}

/** A device of the account (`GET /me/devices`, R-3.8.6). */
export interface AccountDevice {
  readonly id: string;
  readonly name: string;
  /** RFC 3339. */
  readonly createdAt: string;
  readonly lastUsedAt: string | null;
  /** This computer. */
  readonly current: boolean;
}

/**
 * An agent token of the account on a server (`GET /agent-tokens`, R-3.8.7; accounts::agents
 * `AgentTokenView`), with whether this computer pushes a local agent's work with it (R-3.4.36).
 */
export interface AgentTokenView {
  readonly id: string;
  /** The agent's name (`agent:<name>`). */
  readonly name: string;
  /** `viewer` or `editor`. */
  readonly role: string;
  readonly vaultIds: readonly string[];
  /** RFC 3339; null for one only this computer still lists. */
  readonly createdAt: string | null;
  readonly lastUsedAt: string | null;
  /** This computer pushes its agent's work with it. */
  readonly keptHere: boolean;
  /** Kept here, and the server no longer takes it: the agent's work waits until it is renewed in Connect or its use is stopped. */
  readonly refused: boolean;
}

/**
 * A token Connect issued an agent in the cloud (R-3.6.78; accounts::agents `CloudAgentToken`): the
 * token as Server tokens lists it, never kept here, and its secret, shown once.
 */
export interface CloudAgentToken {
  readonly token: AgentTokenView;
  readonly secret: string;
}

/** A server vault the account is a member of (`GET /vaults`). */
export interface ServerVault {
  readonly id: string;
  readonly name: string;
  /** `owner`, `editor` or `viewer`. */
  readonly role: string;
  /**
   * In Open from server's and Link's list (`serverVaults`): the open vault here (this computer,
   * this browser) that syncs with it, if one does (R-3.6.170); Open from server goes to it
   * instead of downloading it again.
   */
  readonly open?: string;
}

/** What is wrong with a server's certificate (accounts::tls `CertificateProblem`, R-3.4.33). */
export type CertificateProblem =
  | { readonly kind: "selfSigned"; readonly fingerprint: string }
  | { readonly kind: "changed"; readonly pinned: string; readonly presented: string }
  | { readonly kind: "expired" | "wrongName" | "unknownIssuer"; readonly fingerprint: string }
  | { readonly kind: "other"; readonly fingerprint: string; readonly reason: string };

/**
 * Who is who in a vault on a server (sync::people `SyncPeople`; app-sync §3.6, §3.7, §Q7): the
 * account's member handle there, which is the app's person ("Take this" assigns it, "Me" means
 * it), and the names of the actors its Changes feed shows (`user:<id>` a member's handle,
 * `device:<id>` this account's device's name). Empty for a vault on this device only.
 */
export interface SyncPeople {
  readonly me: string | null;
  readonly names: Readonly<Record<string, string>>;
}

/** Nobody known: a vault on this device only, or before the server ever answered. */
export const NO_SYNC_PEOPLE: SyncPeople = { me: null, names: {} };

/** The fingerprint the user may accept: a self-signed certificate's or a changed one's new one; null for a refusal. */
export function acceptable(problem: CertificateProblem): string | null {
  switch (problem.kind) {
    case "selfSigned":
      return problem.fingerprint;
    case "changed":
      return problem.presented;
    case "expired":
    case "wrongName":
    case "unknownIssuer":
    case "other":
      return null;
  }
}

/** The account and sync commands' failure codes (accounts `AccountsError.code`): `io` is the sign-in kept on this computer, `vaultIo` the vault's own files. */
export const ACCOUNTS_ERROR_CODES = [
  "invalidAddress",
  "plainHttp",
  "certificate",
  "unavailable",
  "invalidCredentials",
  "signupClosed",
  "signedOut",
  "notSignedIn",
  "refused",
  "io",
  "vaultIo",
  "internal",
  "filesDiffer",
  "accessLost",
  "connected",
  "notConnected",
  "notEmpty",
  "notFound",
  "invalid",
  "agentSignIn",
] as const;
export type AccountsErrorCode = (typeof ACCOUNTS_ERROR_CODES)[number];

/** A refused account or sync command, as the shell says it: a code the UI words, the field it is about, and what goes with the code. */
export class AccountsFailure extends Error {
  readonly code: AccountsErrorCode;
  readonly field: string | undefined;
  readonly certificate: CertificateProblem | undefined;
  /** For `filesDiffer`: the files that differ, sorted. */
  readonly paths: readonly string[];
  /** The server's own problem code (R-3.8.11), when the refusal came from a server's answer. */
  readonly serverCode: string | undefined;

  constructor(code: AccountsErrorCode, detail?: string, extra: { field?: string; certificate?: CertificateProblem; paths?: readonly string[]; serverCode?: string } = {}) {
    super(detail ?? code);
    this.name = "AccountsFailure";
    this.code = code;
    this.field = extra.field;
    this.certificate = extra.certificate;
    this.paths = extra.paths ?? [];
    this.serverCode = extra.serverCode;
  }
}

/** An account of the server, as its operator's Server page lists it (`GET /server/accounts`, R-3.8.23). */
export interface ServerAccount {
  readonly id: string;
  readonly email: string;
  /** RFC 3339. */
  readonly createdAt: string;
  /** The vaults it owns as account owner (R-3.8.15). */
  readonly vaultsOwned: number;
  /** Its devices signed in now. */
  readonly devices: number;
  /** RFC 3339; null when no device of it was ever used. */
  readonly lastUsedAt: string | null;
  /** Whether it is one of the server's operators (R-3.8.23); every platform reports it (docs/decisions/2026-12-25-the-server-page-s-account-fields-are-required-every-platform.md). */
  readonly operator: boolean;
  /** Whether an operator disabled it (R-3.8.23); every platform reports it (same decision). */
  readonly disabled: boolean;
}

/** Who may sign up, as an operator sets it on the Server page (R-3.8.23): anyone, or only with an invite. */
export type SignupChoice = "open" | "invite";

/** What the Server page shows of a server signed in to (R-3.6.175): every account for its operator, and the vaults this account owns there. */
export interface ServerPage {
  /** Whether this account is one of the server's operators (R-3.8.23: its first account until the role is stored). */
  readonly operator: boolean;
  /** This account's id on the server: the row its operator steps down from. */
  readonly userId: string;
  /** Every account, oldest first; empty unless `operator`. */
  readonly accounts: readonly ServerAccount[];
  /** The vaults this account owns (as account owner, R-3.8.15), which it can move elsewhere. */
  readonly ownVaults: readonly ServerVault[];
}

/** A vault imported with its history (`POST /vaults/import`, R-3.8.24). */
export interface ImportedVault {
  readonly vault: ServerVault;
  /** Its head revision. */
  readonly head: number;
  /** The old server's revision the history was folded up to, as its older versions were gone there; 0 when every change came along. */
  readonly squashed: number;
}

/** Why an invite was not accepted (R-3.8.8, R-3.8.21), in the UI's terms. */
export type InviteRefusal = "expired" | "notFound" | "wrongAccount" | "alreadyMember" | "quota";

/** Accepting an invite: the vault joined, or why not. */
export type InviteOutcome = { readonly joined: ServerVault } | { readonly refused: InviteRefusal };

/** The roles an invite gives (R-3.8.8): owners are made by a role change. */
export type InviteRole = "editor" | "viewer";

/** An open invite of a vault on a server (`GET /vaults/{id}/invites`, R-3.8.8; vault_core `VaultInvite`). */
export interface VaultInvite {
  readonly id: string;
  readonly email: string;
  readonly role: InviteRole;
  /** RFC 3339. */
  readonly createdAt: string;
  /** RFC 3339. */
  readonly expiresAt: string;
}

/**
 * A vault's invites as Settings → People shows them (vault_core `VaultInvites`): whether this
 * account owns the vault, the role the server gives it, and for an owner the open invites,
 * newest first; empty for anyone else, who is never asked for them.
 */
export interface VaultInvites {
  readonly owner: boolean;
  readonly invites: readonly VaultInvite[];
}

/** An invite just made (vault_core `CreatedInvite`): the invite and its link (R-3.8.22), shown once. */
export interface CreatedInvite {
  readonly invite: VaultInvite;
  readonly link: string;
}

/** The desktop shell's accounts and the vaults' connections to servers; on the web, the account on the server that serves the app. */
export interface AccountsApi {
  /**
   * The one server the app signs in to, when it has no choice (the web app's: the server that
   * serves it, R-3.12.8): no address is asked for, and Open from server downloads into the
   * browser's own storage, no folder picked (R-3.12.12).
   */
  readonly fixedServer?: string;
  /** Every server this computer has an account or an accepted certificate for, in URL order. */
  list(): Promise<readonly AccountView[]>;
  /** Signs in; the device name defaults to the host name in the shell. */
  signIn(request: SignInRequest): Promise<AccountView>;
  /** Creates an account and signs in; `signupClosed` when the server takes no more. */
  signUp(request: SignInRequest): Promise<AccountView>;
  /** Signs out; whether the server was told. */
  signOut(server: string): Promise<{ readonly serverTold: boolean }>;
  devices(server: string): Promise<readonly AccountDevice[]>;
  /** Revokes a device; true when it was this computer's own, which is signed out instead. */
  revokeDevice(server: string, deviceId: string): Promise<boolean>;
  /** Null when the app may talk to the server; else what is wrong with its certificate. */
  checkCertificate(server: string): Promise<CertificateProblem | null>;
  /** Accepts the certificate with `fingerprint` if the server still shows it. */
  acceptCertificate(server: string, fingerprint: string): Promise<string | null>;
  forgetCertificate(server: string): Promise<void>;
  /** The account's vaults on the server. */
  serverVaults(server: string): Promise<readonly ServerVault[]>;
  /** Uploads an open vault as a new server vault (named as the vault unless `name`). */
  upload(vault: string, server: string, name?: string): Promise<void>;
  /** Links an open vault to a server vault; `filesDiffer` with the paths when a file differs. */
  link(vault: string, server: string, vaultId: string): Promise<void>;
  /** Downloads a server vault into the empty `folder` and opens it; the new vault's id. */
  open(server: string, vaultId: string, folder: string): Promise<string>;
  /**
   * New vault (docs/proposals/open-vaults-and-unknown-projects.md §3, R-3.12.12), where the
   * platform keeps a server vault in the browser's own storage (the web app): a new server vault
   * named `name` (`POST /vaults`, as an Upload makes one), and a vault set up as every new vault
   * is (`created`: the statuses and starter templates in the app's language), named `name`, in
   * the browser folder that server vault syncs into, then syncing; the new vault's id. Absent
   * (the desktop app): the app makes the vault in an empty folder picked and uploads it.
   */
  createVault?(server: string, name: string, created: NewVault): Promise<string>;
  /**
   * Refuses a folder a New vault can't be made in, as Open from server refuses its folder: one the
   * user did not pick, or inside a vault or holding one (`invalid`), or not empty (`notEmpty`),
   * where the platform has folders (the desktop app). Nothing is written.
   */
  checkNewFolder?(folder: string): Promise<void>;
  /** Stops syncing an open vault; every file stays. */
  disconnect(vault: string): Promise<void>;
  /** Who is who in an open vault on a server: the server's answer, else the names last kept (never refused for being offline). */
  people(vault: string): Promise<SyncPeople>;
  /**
   * The server what was typed names (R-3.8.22), where the platform can look it up (the desktop
   * app): a server's address as it is, else the server an email address's or a domain's
   * `/.well-known/allmend` names. Absent: what was typed is the address.
   */
  findServer?(text: string): Promise<string>;
  /**
   * What a server offers (`GET /info`, R-3.8.20), where the platform can ask (the web app, its
   * own server; the desktop app, any); null when the server doesn't say. Absent: the sign-in
   * offers everything.
   */
  info?(server: string): Promise<ServerInfo | null>;
  /**
   * Whether this account owns the open vault `vault` on its server, and for an owner its open
   * invites (R-3.8.8; docs/proposals/open-vaults-and-unknown-projects.md, task 06), where the
   * platform can (the web and desktop apps). `notConnected` for a vault on this device only.
   */
  vaultInvites?(vault: string): Promise<VaultInvites>;
  /**
   * Invites `email` as `role` to the open vault `vault`'s server vault, valid the server's
   * default 7 days (R-3.8.8): the invite and its link, which the server sends nowhere. Refused
   * with the server's code: `already_member`, `invite_pending`, `forbidden` (not an owner), a
   * quota (field `quota`), an address that is none (field `email`).
   */
  invite?(vault: string, email: string, role: InviteRole): Promise<CreatedInvite>;
  /** Withdraws an open invite of the open vault `vault`'s server vault (R-3.8.8). */
  revokeInvite?(vault: string, inviteId: string): Promise<void>;
  /** Accepts an invite on a server signed in to (R-3.8.22), where the platform can (the web and desktop apps). */
  acceptInvite?(server: string, token: string): Promise<InviteOutcome>;
  /** The Server page of a server signed in to (R-3.6.175, R-3.8.23), where the platform can (the web and desktop apps). */
  serverPage?(server: string): Promise<ServerPage>;
  /**
   * For an operator (R-3.8.23), where the platform can (the web and desktop apps): makes `userId` an operator
   * too, or with `operator` false steps this account down from the role (the last operator can't:
   * `last_operator`).
   */
  setOperator?(server: string, userId: string, operator: boolean): Promise<void>;
  /** For an operator (R-3.8.23), where the platform can (the web and desktop apps): who may sign up from now on. */
  setSignup?(server: string, mode: SignupChoice): Promise<void>;
  /**
   * For an operator (R-3.8.23), where the platform can (the web and desktop apps): disables another account
   * (it can't sign in, its devices and agent tokens are refused; nothing is removed), or with
   * `disabled` false enables it again.
   */
  setAccountDisabled?(server: string, userId: string, disabled: boolean): Promise<void>;
  /**
   * For an operator (R-3.8.23), where the platform can (the web and desktop apps): removes another account with
   * its devices, agent tokens, memberships and the invites it sent; refused (`account_owner`) while
   * it owns a vault.
   */
  removeAccount?(server: string, userId: string): Promise<void>;
  /**
   * Where a server vault's history archive (R-3.8.24) is downloaded from, where the platform can
   * (the web app), once the server has said the vault is there for this account: the browser then
   * streams the archive to disk itself, so the page never holds it.
   */
  exportVault?(server: string, vaultId: string): Promise<string>;
  /**
   * Saves a server vault's history archive (R-3.8.24) where the user picks in the system's dialog,
   * `fileName` suggested, streamed there from the server (the desktop app); false when the user
   * cancelled.
   */
  exportVaultFile?(server: string, vaultId: string, fileName: string): Promise<boolean>;
  /** The account's agent tokens on a server (R-3.8.7, §Q11 (a)), where the platform can (the desktop app). */
  agentTokens?(server: string): Promise<readonly AgentTokenView[]>;
  /** Revokes one; one this computer keeps stays kept, refused, so its agent's work waits. */
  revokeAgentToken?(server: string, id: string): Promise<void>;
  /**
   * Gives a local agent its own token on an open vault's server (R-3.4.36, §Q22 (b)), `viewer` when
   * `readOnly`, kept on this computer for the agent's pushes; renews a refused one.
   */
  issueAgentToken?(vault: string, agent: string, readOnly: boolean): Promise<AgentTokenView>;
  /**
   * Gives an agent in the cloud that cannot sign in through OAuth its own token on an open vault's
   * server (R-3.6.78), `viewer` when `readOnly`; its secret is returned to show once and is never
   * kept on this computer (the desktop app).
   */
  issueCloudAgentToken?(vault: string, agent: string, readOnly: boolean): Promise<CloudAgentToken>;
  /** Stops using the token kept for `agent`: revoked on the server, forgotten here, and the device vouches for the agent again; whether the server was told. */
  forgetAgentToken?(server: string, agent: string): Promise<boolean>;
  /**
   * Gives `agent` back a token with the `role` and server vaults it had before Connect replaced
   * its token (R-3.6.78, assumed 2026-12-23, not confirmed); one that has them already is kept.
   */
  restoreAgentToken?(server: string, agent: string, role: string, vaultIds: readonly string[]): Promise<AgentTokenView>;
  /** Imports a history archive as a new vault of this account (R-3.8.24), named as the archive says unless `name`. */
  importVault?(server: string, archive: Blob, name?: string): Promise<ImportedVault>;
  /**
   * Imports a history archive the user picks in the system's dialog as a new vault of this account
   * (R-3.8.24), streamed from the file (the desktop app); null when the user cancelled.
   */
  importVaultFile?(server: string): Promise<ImportedVault | null>;
}

export interface SignInRequest {
  readonly server: string;
  readonly email: string;
  readonly password: string;
  /** Empty or absent: the host name. */
  readonly deviceName?: string;
  /**
   * For a sign-up: the invite token that lets its invited address create an account where the
   * server takes no new ones (R-3.8.2, assumed 2026-12-22, not confirmed).
   */
  readonly invite?: string;
}

/** The shell's account and sync commands (app/src-tauri/src/accounts/mod.rs, sync/mod.rs). */
export const ACCOUNT_COMMANDS = {
  list: "accounts_list",
  signIn: "accounts_sign_in",
  signUp: "accounts_sign_up",
  signOut: "accounts_sign_out",
  devices: "accounts_devices",
  revokeDevice: "accounts_revoke_device",
  checkCertificate: "accounts_check_certificate",
  acceptCertificate: "accounts_accept_certificate",
  forgetCertificate: "accounts_forget_certificate",
  serverVaults: "sync_server_vaults",
  upload: "sync_upload",
  link: "sync_link",
  open: "sync_open",
  checkNewFolder: "sync_check_new_folder",
  disconnect: "sync_disconnect",
  people: "sync_people",
  findServer: "accounts_find_server",
  info: "accounts_info",
  acceptInvite: "accounts_accept_invite",
  vaultInvites: "accounts_vault_invites",
  invite: "accounts_invite",
  revokeInvite: "accounts_revoke_invite",
  serverPage: "accounts_server_page",
  setOperator: "accounts_set_operator",
  setSignup: "accounts_set_signup",
  setAccountDisabled: "accounts_set_account_disabled",
  removeAccount: "accounts_remove_account",
  exportVaultFile: "accounts_export_vault",
  importVaultFile: "accounts_import_vault",
  agentTokens: "accounts_agent_tokens",
  revokeAgentToken: "accounts_revoke_agent_token",
  issueAgentToken: "accounts_issue_agent_token",
  issueCloudAgentToken: "accounts_issue_cloud_agent_token",
  forgetAgentToken: "accounts_forget_agent_token",
  restoreAgentToken: "accounts_restore_agent_token",
} as const;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

const optionalString = (value: unknown): value is string | null | undefined => value === null || value === undefined || typeof value === "string";

function fail(command: string, what: string): never {
  throw new TypeError(`${command}: ${what}`);
}

/** Checks one `AccountView`. */
export function decodeAccount(raw: unknown, command: string = ACCOUNT_COMMANDS.list): AccountView {
  if (!isRecord(raw)) fail(command, "not an object");
  const { server, email, deviceId, deviceName, signedIn, storedIn, certificate } = raw;
  if (typeof server !== "string") fail(command, "server");
  if (!optionalString(email) || !optionalString(deviceId) || !optionalString(deviceName) || !optionalString(certificate)) fail(command, "email, deviceId, deviceName or certificate");
  if (typeof signedIn !== "boolean") fail(command, "signedIn");
  if (storedIn !== null && storedIn !== undefined && storedIn !== "keychain" && storedIn !== "file") fail(command, "storedIn");
  return { server, email: email ?? null, deviceId: deviceId ?? null, deviceName: deviceName ?? null, signedIn, storedIn: storedIn ?? null, certificate: certificate ?? null };
}

export function decodeAccounts(raw: unknown): readonly AccountView[] {
  if (!Array.isArray(raw)) fail(ACCOUNT_COMMANDS.list, "not a list");
  return raw.map((item) => decodeAccount(item));
}

export function decodeDevices(raw: unknown): readonly AccountDevice[] {
  const command = ACCOUNT_COMMANDS.devices;
  if (!Array.isArray(raw)) fail(command, "not a list");
  return raw.map((item: unknown) => {
    if (!isRecord(item)) fail(command, "not an object");
    const { id, name, createdAt, lastUsedAt, current } = item;
    if (typeof id !== "string" || typeof name !== "string" || typeof createdAt !== "string") fail(command, "id, name or createdAt");
    if (!optionalString(lastUsedAt) || typeof current !== "boolean") fail(command, "lastUsedAt or current");
    return { id, name, createdAt, lastUsedAt: lastUsedAt ?? null, current };
  });
}

export function decodeServerVaults(raw: unknown): readonly ServerVault[] {
  const command = ACCOUNT_COMMANDS.serverVaults;
  if (!Array.isArray(raw)) fail(command, "not a list");
  return raw.map((item: unknown) => decodeServerVault(command, item));
}

function decodeServerVault(command: string, item: unknown): ServerVault {
  if (!isRecord(item)) fail(command, "not an object");
  const { id, name, role, open } = item;
  if (typeof id !== "string" || typeof name !== "string" || typeof role !== "string") fail(command, "id, name or role");
  if (!optionalString(open)) fail(command, "open");
  return { id, name, role, ...(typeof open === "string" ? { open } : {}) };
}

/** A count the shell sends: a whole number from 0. */
const isCount = (value: unknown): value is number => typeof value === "number" && Number.isSafeInteger(value) && value >= 0;

/** Checks `GET /info`'s answer as the shell passes it on, in the server's own shape (R-3.8.20): null when the server doesn't say. */
export function decodeInfo(raw: unknown): ServerInfo | null {
  if (raw === null || raw === undefined) return null;
  return decodeServerInfo(raw) ?? fail(ACCOUNT_COMMANDS.info, "not a server's info");
}

/** Checks one `AgentTokenView`. */
export function decodeAgentToken(raw: unknown, command: string = ACCOUNT_COMMANDS.issueAgentToken): AgentTokenView {
  if (!isRecord(raw)) fail(command, "not an object");
  const { id, name, role, vaultIds, createdAt, lastUsedAt, keptHere, refused } = raw;
  if (typeof id !== "string" || typeof name !== "string" || typeof role !== "string") fail(command, "id, name or role");
  if (!isStrings(vaultIds)) fail(command, "vaultIds");
  if (!optionalString(createdAt) || !optionalString(lastUsedAt)) fail(command, "createdAt or lastUsedAt");
  if (typeof keptHere !== "boolean" || typeof refused !== "boolean") fail(command, "keptHere or refused");
  return { id, name, role, vaultIds: [...vaultIds], createdAt: createdAt ?? null, lastUsedAt: lastUsedAt ?? null, keptHere, refused };
}

/** Checks the shell's `CloudAgentToken`: a token not kept here, and a secret that is not empty. */
export function decodeCloudAgentToken(raw: unknown): CloudAgentToken {
  const command = ACCOUNT_COMMANDS.issueCloudAgentToken;
  if (!isRecord(raw)) fail(command, "not an object");
  const { token, secret } = raw;
  if (typeof secret !== "string" || secret === "") fail(command, "secret");
  return { token: decodeAgentToken(token, command), secret };
}

export function decodeAgentTokens(raw: unknown): readonly AgentTokenView[] {
  const command = ACCOUNT_COMMANDS.agentTokens;
  if (!Array.isArray(raw)) fail(command, "not a list");
  return raw.map((item: unknown) => decodeAgentToken(item, command));
}

/** Checks the shell's Server page (accounts::server `ServerPage`, R-3.6.175). */
export function decodeServerPage(raw: unknown): ServerPage {
  const command = ACCOUNT_COMMANDS.serverPage;
  if (!isRecord(raw)) fail(command, "not an object");
  const { userId, operator, accounts, ownVaults } = raw;
  if (typeof operator !== "boolean" || !Array.isArray(accounts) || !Array.isArray(ownVaults)) fail(command, "operator, accounts or ownVaults");
  if (typeof userId !== "string" || userId === "") fail(command, "userId");
  return {
    operator,
    userId,
    accounts: accounts.map((item: unknown) => {
      if (!isRecord(item)) fail(command, "not an account");
      const { id, email, createdAt, vaultsOwned, devices, lastUsedAt, operator: runs, disabled } = item;
      if (typeof id !== "string" || typeof email !== "string" || typeof createdAt !== "string" || !optionalString(lastUsedAt)) fail(command, "an account's id, email or dates");
      if (!isCount(vaultsOwned) || !isCount(devices)) fail(command, "an account's counts");
      if (typeof runs !== "boolean" || typeof disabled !== "boolean") fail(command, "an account's operator or disabled");
      return { id, email, createdAt, vaultsOwned, devices, lastUsedAt: lastUsedAt ?? null, operator: runs, disabled };
    }),
    ownVaults: ownVaults.map((item: unknown) => decodeServerVault(command, item)),
  };
}

/** Checks an import's outcome (accounts::server `ImportedVault`, R-3.8.24): null when the user cancelled. */
export function decodeImported(raw: unknown): ImportedVault | null {
  const command = ACCOUNT_COMMANDS.importVaultFile;
  if (raw === null || raw === undefined) return null;
  if (!isRecord(raw)) fail(command, "not an object");
  const { vault, head, squashed } = raw;
  if (!isCount(head) || !isCount(squashed)) fail(command, "head or squashed");
  return { vault: decodeServerVault(command, vault), head, squashed };
}

const INVITE_REFUSALS: readonly InviteRefusal[] = ["expired", "notFound", "wrongAccount", "alreadyMember", "quota"];

/** Checks an invite's outcome (vault_core `InviteOutcome`: `{joined}` or `{refused}`). */
export function decodeInviteOutcome(raw: unknown): InviteOutcome {
  const command = ACCOUNT_COMMANDS.acceptInvite;
  if (!isRecord(raw)) fail(command, "not an object");
  const { joined, refused } = raw;
  if (joined !== undefined) return { joined: decodeServerVault(command, joined) };
  const refusal = INVITE_REFUSALS.find((r) => r === refused);
  return refusal === undefined ? fail(command, "joined or refused") : { refused: refusal };
}

function decodeVaultInvite(command: string, raw: unknown): VaultInvite {
  if (!isRecord(raw)) fail(command, "not an invite");
  const { id, email, role, createdAt, expiresAt } = raw;
  if (typeof id !== "string" || typeof email !== "string" || typeof createdAt !== "string" || typeof expiresAt !== "string") fail(command, "an invite's id, email or dates");
  if (role !== "editor" && role !== "viewer") fail(command, "an invite's role");
  return { id, email, role, createdAt, expiresAt };
}

/** Checks the shell's `VaultInvites`: no invites listed to an account that is not an owner. */
export function decodeVaultInvites(raw: unknown): VaultInvites {
  const command = ACCOUNT_COMMANDS.vaultInvites;
  if (!isRecord(raw)) fail(command, "not an object");
  const { owner, invites } = raw;
  if (typeof owner !== "boolean" || !Array.isArray(invites)) fail(command, "owner or invites");
  if (!owner && invites.length > 0) fail(command, "invites for an account that is no owner");
  return { owner, invites: invites.map((item: unknown) => decodeVaultInvite(command, item)) };
}

/** Checks the shell's `CreatedInvite`: an invite and a link that is not empty. */
export function decodeCreatedInvite(raw: unknown): CreatedInvite {
  const command = ACCOUNT_COMMANDS.invite;
  if (!isRecord(raw)) fail(command, "not an object");
  const { invite, link } = raw;
  if (typeof link !== "string" || link === "") fail(command, "link");
  return { invite: decodeVaultInvite(command, invite), link };
}

/** Checks one `SyncPeople`. */
export function decodeSyncPeople(raw: unknown): SyncPeople {
  const command = ACCOUNT_COMMANDS.people;
  if (!isRecord(raw)) fail(command, "not an object");
  const { me, names } = raw;
  if (!optionalString(me)) fail(command, "me");
  if (!isRecord(names) || !Object.values(names).every((n) => typeof n === "string")) fail(command, "names");
  return { me: me ?? null, names: { ...(names as Record<string, string>) } };
}

/** A certificate problem, or undefined for anything that is not one. */
export function certificateIn(raw: unknown): CertificateProblem | undefined {
  if (!isRecord(raw)) return undefined;
  const { kind, fingerprint, pinned, presented, reason } = raw;
  switch (kind) {
    case "selfSigned":
    case "expired":
    case "wrongName":
    case "unknownIssuer":
      return typeof fingerprint === "string" ? { kind, fingerprint } : undefined;
    case "changed":
      return typeof pinned === "string" && typeof presented === "string" ? { kind, pinned, presented } : undefined;
    case "other":
      return typeof fingerprint === "string" && typeof reason === "string" ? { kind, fingerprint, reason } : undefined;
    default:
      return undefined;
  }
}

export function decodeCertificateCheck(raw: unknown): CertificateProblem | null {
  if (raw === null || raw === undefined) return null;
  return certificateIn(raw) ?? fail(ACCOUNT_COMMANDS.checkCertificate, "not a certificate problem");
}

/** `VaultSync`'s vault id (the rest is the state, which the `syncStatus` event brings as well). */
export function decodeVaultSync(command: string): (raw: unknown) => string {
  return (raw) => {
    const vault = isRecord(raw) ? raw["vault"] : undefined;
    if (typeof vault !== "string") fail(command, "vault");
    return vault;
  };
}

function isCode(value: unknown): value is AccountsErrorCode {
  return ACCOUNTS_ERROR_CODES.some((code) => code === value);
}

const isStrings = (value: unknown): value is readonly string[] => Array.isArray(value) && value.every((v) => typeof v === "string");

/** A rejection of an account or sync command as an AccountsFailure: `internal` for anything that is not the shell's error. */
export function toAccountsFailure(raw: unknown): AccountsFailure {
  if (raw instanceof AccountsFailure) return raw;
  const code = isRecord(raw) ? raw["code"] : undefined;
  if (isRecord(raw) && isCode(code)) {
    const { message: said, field: about, certificate: problem, paths: files, serverCode: theirs } = raw;
    const message = typeof said === "string" ? said : undefined;
    const field = typeof about === "string" ? about : undefined;
    const certificate = certificateIn(problem);
    const paths = isStrings(files) ? files : undefined;
    const serverCode = typeof theirs === "string" ? theirs : undefined;
    return new AccountsFailure(code, message, {
      ...(field === undefined ? {} : { field }),
      ...(certificate === undefined ? {} : { certificate }),
      ...(paths === undefined ? {} : { paths }),
      ...(serverCode === undefined ? {} : { serverCode }),
    });
  }
  if (raw instanceof Error) return new AccountsFailure("internal", raw.message);
  return new AccountsFailure("internal", typeof raw === "string" ? raw : undefined);
}
