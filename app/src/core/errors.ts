// Errors from the core carry a language-neutral code; the UI maps each code to a message from the
// catalogues (docs/SPEC.md section 5: error codes stay language-neutral). TODO(core-api): the codes.

export const CORE_ERROR_CODES = ["unavailable", "notFound", "conflict", "invalid", "io", "internal"] as const;
export type CoreErrorCode = (typeof CORE_ERROR_CODES)[number];

export class CoreError extends Error {
  readonly code: CoreErrorCode;
  /** The argument an `invalid` error is about (the core's ApiError `field`), when it names one. */
  readonly field: string | undefined;

  constructor(code: CoreErrorCode, detail?: string, field?: string) {
    super(detail ?? code);
    this.name = "CoreError";
    this.code = code;
    this.field = field;
  }
}

function isCode(value: unknown): value is CoreErrorCode {
  return typeof value === "string" && (CORE_ERROR_CODES as readonly string[]).includes(value);
}

/**
 * Turns anything a call rejected with into a CoreError. The shell sends `{ code, message, field? }`;
 * anything else (a string from Tauri, a thrown value) is an internal error.
 */
export function toCoreError(raw: unknown): CoreError {
  if (raw instanceof CoreError) return raw;
  if (typeof raw === "object" && raw !== null && "code" in raw) {
    const { code } = raw;
    const message = "message" in raw && typeof raw.message === "string" ? raw.message : undefined;
    const field = "field" in raw && typeof raw.field === "string" ? raw.field : undefined;
    if (isCode(code)) return new CoreError(code, message, field);
  }
  if (raw instanceof Error) return new CoreError("internal", raw.message);
  return new CoreError("internal", typeof raw === "string" ? raw : undefined);
}
