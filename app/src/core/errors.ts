// SPDX-License-Identifier: AGPL-3.0-or-later
// Errors from the core carry a language-neutral code; the UI maps each code to a message from the
// catalogues (docs/SPEC.md section 5: error codes stay language-neutral). TODO(core-api): the codes.

import type { Hold } from "./types";

export const CORE_ERROR_CODES = ["unavailable", "notFound", "conflict", "invalid", "io", "internal"] as const;
export type CoreErrorCode = (typeof CORE_ERROR_CODES)[number];

/** Why the record of connections can't be changed now (R-3.6.77): the one list the refusal and `records` both read. */
export const CONNECTIONS_LOCKS = ["unreadable", "newerVersion"] as const;
export type ConnectionsLock = (typeof CONNECTIONS_LOCKS)[number];

function isConnectionsLock(value: unknown): value is ConnectionsLock {
  return CONNECTIONS_LOCKS.some((lock) => lock === value);
}

/**
 * A refusal the app says in its own words (the core's ApiError `refusal`, R-3.10.3): a
 * language-neutral kind and the names its message needs.
 */
export type CoreRefusal =
  | {
      /**
       * `linkTakenOver`: a file op would make a link that points at another file point at this
       * one (R-3.10.25).
       */
      readonly kind: "linkTakenOver";
      /** The note holding the link, by path. */
      readonly note: string;
      /** The link's target as written. */
      readonly link: string;
    }
  | {
      /** `duplicateBlockerId`: the blocker's `@id` is on another task as well (R-3.10.29). */
      readonly kind: "duplicateBlockerId";
      /** The duplicate id. */
      readonly id: string;
    }
  | {
      /** `readOnly`: a file the app would write is read-only, so it was left as it is (R-3.6.76, R-3.6.81). */
      readonly kind: "readOnly";
      /** The file, at the end of its symbolic links. */
      readonly path: string;
    }
  | {
      /** `connectionsLocked`: the record of connections can't be changed now, so nothing was written (R-3.6.77). */
      readonly kind: "connectionsLocked";
      /** The record's file. */
      readonly path: string;
      readonly why: ConnectionsLock;
    }
  | {
      /** `invalidInput`: a procedure's input value can't go into the run (R-3.1.78, R-3.10.44); nothing was written. */
      readonly kind: "invalidInput";
      /** The input as the procedure names it; empty when the values together are refused. */
      readonly input: string;
    }
  | {
      /** `inputName`: the "/" menu's Input field gave a name that can be no input of the procedure (R-3.10.53); nothing was edited. */
      readonly kind: "inputName";
      readonly reason: InputNameProblem;
    }
  | {
      /** `claimRefused`: "Take this" (or an agent's claim) was refused (R-3.10.30), `reason` says why. */
      readonly kind: "claimRefused";
      readonly reason: ClaimRefusal;
    }
  | {
      /** `syncedVault`: the vault is on a sync server, so its people are its members; no collaborator was added or renamed (R-3.10.46). */
      readonly kind: "syncedVault";
    }
  | {
      /** `damagedMembersFile`: the collaborators file can't be read, so nothing was written to it (R-3.10.46). */
      readonly kind: "damagedMembersFile";
    }
  | {
      /** `parentsProject`: "No project" for a subtask that has its parent task's project (R-3.1.40, R-3.7.15); nothing was written. */
      readonly kind: "parentsProject";
    }
  | {
      /**
       * `unknownProject`: a save names a project that does not exist without saying whether to
       * create it or drop it (R-3.7.15, field `unknown_project`); nothing was written.
       */
      readonly kind: "unknownProject";
      /** The name typed, or the typed `@project(…)` token's value when `token`. */
      readonly name: string;
      /** Whether a typed `@project(…)` token names it. */
      readonly token: boolean;
    }
  | {
      /** `notOwnComment`: a comment is edited and deleted only by its author (R-3.1.89, R-3.10.51); nothing was written. */
      readonly kind: "notOwnComment";
      /** The comment's index in `TaskDetail.comments`. */
      readonly index: number;
      /** Its author as written; null for a work log entry without one. */
      readonly author: string | null;
    };

/**
 * ops::ClaimRefusal (R-3.10.30): why a claim was refused. The app meets `held`, `done`,
 * `cancelled`, `blocked` and `has_status` (no claim mode applies to a person), and `unconfirmable`
 * in a vault on a sync server, whose claims the server confirms (R-3.4.30); `not_ready` and
 * `not_claimed` only an agent meets (R-3.3.79), so those read as the generic refusal.
 */
export type ClaimRefusal =
  | { readonly reason: "held"; readonly hold: Hold }
  | { readonly reason: "done" | "cancelled" | "blocked" | "not_assigned" | "unconfirmable" }
  | { readonly reason: "has_status"; readonly status: string }
  | { readonly reason: "assigned_to_others"; readonly assignees: readonly string[] };

/**
 * The `field` of an `unavailable` error a claim or release gets in a vault on a sync server
 * (R-3.4.30; the shell's sync::claims): `server` when the server couldn't be reached or this
 * computer is signed out of it, `sync` when it didn't confirm for another reason. Nothing was
 * claimed or released.
 */
export const CLAIM_OFFLINE_FIELD = "server";
export const CLAIM_UNCONFIRMED_FIELD = "sync";

export class CoreError extends Error {
  readonly code: CoreErrorCode;
  /** The argument an `invalid` error is about (the core's ApiError `field`), when it names one. */
  readonly field: string | undefined;
  /** What the refusal is about, when the app words it itself. */
  readonly refusal: CoreRefusal | undefined;

  constructor(code: CoreErrorCode, detail?: string, field?: string, refusal?: CoreRefusal) {
    super(detail ?? code);
    this.name = "CoreError";
    this.code = code;
    this.field = field;
    this.refusal = refusal;
  }
}

const isStrings = (value: unknown): value is readonly string[] => Array.isArray(value) && value.every((v) => typeof v === "string");
const isOptionalString = (value: unknown): value is string | null => value === null || typeof value === "string";

/** A `Hold` as the core sends it (ops::Hold; a missing `instance` or `since` is none, a missing `stale` false), or undefined for anything else. */
export function holdIn(raw: unknown): Hold | undefined {
  if (typeof raw !== "object" || raw === null) return undefined;
  const { by, instance = null, since = null, stale = false } = raw as Record<string, unknown>;
  if (!isStrings(by) || !isOptionalString(instance) || !isOptionalString(since) || typeof stale !== "boolean") return undefined;
  return { by: [...by], instance, since, stale };
}

/** The claim refusal in a `claimRefused` refusal, when its reason is one the app knows with what it needs. */
function claimRefusalIn(raw: object): ClaimRefusal | undefined {
  const { reason, hold, status, assignees } = raw as Record<string, unknown>;
  switch (reason) {
    case "held": {
      const parsed = holdIn(hold);
      return parsed === undefined ? undefined : { reason, hold: parsed };
    }
    case "done":
    case "cancelled":
    case "blocked":
    case "not_assigned":
    case "unconfirmable":
      return { reason };
    case "has_status":
      return typeof status === "string" ? { reason, status } : undefined;
    case "assigned_to_others":
      return isStrings(assignees) ? { reason, assignees: [...assignees] } : undefined;
    default:
      return undefined;
  }
}

/** session::InputNameProblem (R-3.10.53): why a name can be no input of a procedure. */
export type InputNameProblem = "empty" | "character" | "variable" | "inputs" | "unwritable";

const INPUT_NAME_PROBLEMS: readonly InputNameProblem[] = ["empty", "character", "variable", "inputs", "unwritable"];

/** The refusal in `raw`, when it is one the app knows; anything else is left out. */
function refusalIn(raw: unknown): CoreRefusal | undefined {
  if (typeof raw !== "object" || raw === null || !("kind" in raw)) return undefined;
  if (raw.kind === "linkTakenOver" && "note" in raw && "link" in raw && typeof raw.note === "string" && typeof raw.link === "string") {
    return { kind: "linkTakenOver", note: raw.note, link: raw.link };
  }
  if (raw.kind === "duplicateBlockerId" && "id" in raw && typeof raw.id === "string") {
    return { kind: "duplicateBlockerId", id: raw.id };
  }
  if (raw.kind === "readOnly" && "path" in raw && typeof raw.path === "string") {
    return { kind: "readOnly", path: raw.path };
  }
  if (raw.kind === "connectionsLocked" && "path" in raw && "why" in raw && typeof raw.path === "string" && isConnectionsLock(raw.why)) {
    return { kind: "connectionsLocked", path: raw.path, why: raw.why };
  }
  if (raw.kind === "invalidInput" && "input" in raw && typeof raw.input === "string") {
    return { kind: "invalidInput", input: raw.input };
  }
  if (raw.kind === "inputName" && "reason" in raw && (INPUT_NAME_PROBLEMS as readonly unknown[]).includes(raw.reason)) {
    return { kind: "inputName", reason: raw.reason as InputNameProblem };
  }
  if (raw.kind === "syncedVault" || raw.kind === "damagedMembersFile" || raw.kind === "parentsProject") return { kind: raw.kind };
  if (raw.kind === "unknownProject" && "name" in raw && typeof raw.name === "string" && "token" in raw && typeof raw.token === "boolean") {
    return { kind: "unknownProject", name: raw.name, token: raw.token };
  }
  if (raw.kind === "notOwnComment" && "index" in raw && typeof raw.index === "number" && "author" in raw && (typeof raw.author === "string" || raw.author === null)) {
    return { kind: "notOwnComment", index: raw.index, author: raw.author };
  }
  if (raw.kind === "claimRefused") {
    const reason = claimRefusalIn(raw);
    return reason === undefined ? undefined : { kind: "claimRefused", reason };
  }
  return undefined;
}

function isCode(value: unknown): value is CoreErrorCode {
  return typeof value === "string" && (CORE_ERROR_CODES as readonly string[]).includes(value);
}

/**
 * Turns anything a call rejected with into a CoreError. The shell sends
 * `{ code, message, field?, refusal? }`;
 * anything else (a string from Tauri, a thrown value) is an internal error.
 */
export function toCoreError(raw: unknown): CoreError {
  if (raw instanceof CoreError) return raw;
  if (typeof raw === "object" && raw !== null && "code" in raw) {
    const { code } = raw;
    const message = "message" in raw && typeof raw.message === "string" ? raw.message : undefined;
    const field = "field" in raw && typeof raw.field === "string" ? raw.field : undefined;
    const refusal = "refusal" in raw ? refusalIn(raw.refusal) : undefined;
    if (isCode(code)) return new CoreError(code, message, field, refusal);
  }
  if (raw instanceof Error) return new CoreError("internal", raw.message);
  return new CoreError("internal", typeof raw === "string" ? raw : undefined);
}
