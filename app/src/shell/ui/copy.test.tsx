// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { copyText, useCopy } from "./copy";

const realClipboard = Object.getOwnPropertyDescriptor(navigator, "clipboard");

function clipboard(writeText: ((text: string) => Promise<void>) | undefined) {
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: writeText === undefined ? undefined : { writeText } });
}

afterEach(() => {
  if (realClipboard === undefined) Reflect.deleteProperty(navigator, "clipboard");
  else Object.defineProperty(navigator, "clipboard", realClipboard);
});

describe("copying to the clipboard (review app-ui#6)", () => {
  it("writes the text, and rejects without a clipboard or when it refuses", async () => {
    const writeText = vi.fn(() => Promise.resolve());
    clipboard(writeText);
    await copyText("hello");
    expect(writeText).toHaveBeenCalledWith("hello");
    clipboard(undefined);
    await expect(copyText("hello")).rejects.toThrow("no clipboard");
    clipboard(() => Promise.reject(new Error("denied")));
    await expect(copyText("hello")).rejects.toThrow("denied");
  });

  it("says how the copy went", async () => {
    clipboard(() => Promise.resolve());
    const { result } = renderHook(() => useCopy("link"));
    expect(result.current.copied).toBe("no");
    await act(async () => {
      result.current.copy();
      await Promise.resolve();
    });
    expect(result.current.copied).toBe("yes");
    clipboard(undefined);
    await act(async () => {
      result.current.copy();
      await Promise.resolve();
    });
    expect(result.current.copied).toBe("failed");
  });
});
