import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { CORE_ERROR_CODES, CoreError, toCoreError } from "./errors";

describe("toCoreError", () => {
  it("keeps the code and message the shell sends", () => {
    for (const code of CORE_ERROR_CODES) {
      const error = toCoreError({ code, message: "detail" });
      expect(error).toBeInstanceOf(CoreError);
      expect(error.code).toBe(code);
      expect(error.message).toBe("detail");
    }
  });

  it("passes a CoreError through unchanged", () => {
    const error = new CoreError("conflict");
    expect(toCoreError(error)).toBe(error);
    expect(error.message).toBe("conflict");
  });

  it("turns anything else into an internal error", () => {
    fc.assert(
      fc.property(fc.anything(), (raw) => {
        const error = toCoreError(raw);
        expect(CORE_ERROR_CODES).toContain(error.code);
      }),
    );
    expect(toCoreError("command core_open_vault not found").code).toBe("internal");
    expect(toCoreError(new Error("boom")).message).toBe("boom");
    expect(toCoreError({ code: "teapot" }).code).toBe("internal");
  });
});
