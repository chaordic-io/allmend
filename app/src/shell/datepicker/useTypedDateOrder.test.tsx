// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import { DATE_FORMAT_STORAGE_KEY } from "../../i18n/dateFormat";
import { I18nProvider } from "../../i18n/I18nProvider";
import { createFakeCore, type FakeCore } from "../../test/fakeCore";
import { useTypedDateOrder } from "./useTypedDateOrder";

// R-3.6.7, R-3.7.12: the field's order comes from the core's capture grammar with "Follow language".

afterEach(() => {
  window.localStorage.clear();
});

async function orderIn(locale: string, core: FakeCore = createFakeCore()) {
  const wrapper = ({ children }: { readonly children: ReactNode }) => (
    <CoreProvider core={core}>
      <I18nProvider languages={[locale]}>{children}</I18nProvider>
    </CoreProvider>
  );
  const hook = renderHook(() => useTypedDateOrder(), { wrapper });
  for (let i = 0; i < 5; i += 1) await act(() => Promise.resolve());
  return hook;
}

describe("the order a typed date is read in", () => {
  it("is the core's grammar order with Follow language, asked once per grammar", async () => {
    const core = createFakeCore();
    const asked = vi.spyOn(core, "captureDateOrder");
    expect((await orderIn("en-US", core)).result.current).toBe("mdy");
    expect(asked).toHaveBeenCalledWith("en-US");
    const calls = asked.mock.calls.length;
    expect((await orderIn("en-US", core)).result.current).toBe("mdy");
    expect(asked).toHaveBeenCalledTimes(calls);
  });

  it("is the fixed format's order when one is chosen", async () => {
    window.localStorage.setItem(DATE_FORMAT_STORAGE_KEY, "ymd");
    expect((await orderIn("en-US")).result.current).toBe("ymd");
  });

  it("stays unknown (ISO only) when the core can't answer", async () => {
    const core = createFakeCore();
    core.failNext("captureDateOrder", new CoreError("internal"));
    expect((await orderIn("en-US", core)).result.current).toBeNull();
  });
});
