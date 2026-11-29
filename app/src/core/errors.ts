// Errors from the core carry a language-neutral code; the UI maps each code to a message from the
// catalogues (docs/SPEC.md section 5: error codes stay language-neutral). TODO(core-api): the codes.

import type { Hold } from "./types";

export const CORE_ERROR_CODES = ["unavailable", "notFound", "conflict", "invalid", "io", "internal"] as const;
export type CoreErrorCode = (typeof CORE_ERROR_CODES)[number];

/**
 * A refusal the app says in its own words (the core's ApiError `refusal`, R-3.10.3): a
 * language-neutral kind and the names its message needs.
 */
export type CoreRefusal =
  | {
      /** `danglingLink`: a file op's new path is what a link that points nowhere names (R-3.10.25). */
      readonly kind: "danglingLink";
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
      /** `claimRefused`: "Take this" (or an agent's claim) was refused (R-3.10.30), `reason` says why. */
      readonly kind: "claimRefused";
      readonly reason: ClaimRefusal;
    };

/**
 * ops::ClaimRefusal (R-3.10.30): why a claim was refused. The app only meets `held`, `done`,
 * `cancelled`, `blocked` and `has_status` (no claim mode applies to a person), and knows them all
 * but `unconfirmable`, which only a claim a sync server confirms meets (R-3.4.30; the app has no
 * sync yet), so it reads as the generic refusal.
 */
export type ClaimRefusal =
  | { readonly reason: "held"; readonly hold: Hold }
  | { readonly reason: "done" | "cancelled" | "blocked" | "not_assigned" }
  | { readonly reason: "has_status"; readonly status: string }
  | { readonly reason: "assigned_to_others"; readonly assignees: readonly string[] };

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
      return { reason };
    case "has_status":
      return typeof status === "string" ? { reason, status } : undefined;
    case "assigned_to_others":
      return isStrings(assignees) ? { reason, assignees: [...assignees] } : undefined;
    default:
      return undefined;
  }
}

/** The refusal in `raw`, when it is one the app knows; anything else is left out. */
function refusalIn(raw: unknown): CoreRefusal | undefined {
  if (typeof raw !== "object" || raw === null || !("kind" in raw)) return undefined;
  if (raw.kind === "danglingLink" && "note" in raw && "link" in raw && typeof raw.note === "string" && typeof raw.link === "string") {
    return { kind: "danglingLink", note: raw.note, link: raw.link };
  }
  if (raw.kind === "duplicateBlockerId" && "id" in raw && typeof raw.id === "string") {
    return { kind: "duplicateBlockerId", id: raw.id };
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
