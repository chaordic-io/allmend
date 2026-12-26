// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import { CoreProvider } from "../core/CoreProvider";
import type { CapturePreview } from "../core/types";
import { I18nProvider } from "../i18n/I18nProvider";
import { createFakeCore, emptyPreview, VAULT } from "../test/fakeCore";
import { appStateOf } from "../test/render";
import { AppStateProvider } from "./AppState";
import { unknownProject, useCaptureState } from "./CaptureField";

describe("R-3.7.15: the reading a save decides by", () => {
  it("is the newest answer itself, even from a render that has not caught up with it", async () => {
    // Regression: `current()` paired "the newest request is answered" (a ref, set at once) with
    // the preview of the render it came from, which can be older, so a save could decide by a
    // reading of other text.
    const core = createFakeCore();
    let answer: (preview: CapturePreview) => void = () => undefined;
    core.capturePreview = () =>
      new Promise((resolve) => {
        answer = resolve;
      });
    const wrapper = ({ children }: { readonly children: ReactNode }) => (
      <CoreProvider core={core}>
        <I18nProvider languages={["en-GB"]}>
          <AppStateProvider value={appStateOf(VAULT)}>{children}</AppStateProvider>
        </I18nProvider>
      </CoreProvider>
    );
    const { result } = renderHook(() => useCaptureState(VAULT), { wrapper });
    act(() => {
      result.current.change("Plan #Garden", 12);
    });
    const stale = result.current;
    expect(stale.current()).toBeNull();
    const reading: CapturePreview = { ...emptyPreview("Plan", []), project: { name: "Garden", exists: false, key: null } };
    await act(async () => {
      answer(reading);
      await Promise.resolve();
    });
    expect(stale.current()).toEqual(reading);
    expect(unknownProject(stale)?.name).toBe("Garden");
    // Under a parent ("Add subtask", R-3.6.158) a `#Name` is title text: nothing to ask.
    expect(unknownProject(stale, true)).toBeNull();
  });

  it("asks about a typed @project(key) naming no project, under a parent too, and never about one that exists", () => {
    // docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md
    const state = (project: CapturePreview["project"]) => ({ current: () => ({ ...emptyPreview("Plan", []), project }) }) as unknown as Parameters<typeof unknownProject>[0];
    const token = { name: "acme", exists: false, key: null, token: true };
    expect(unknownProject(state(token))).toEqual(token);
    expect(unknownProject(state(token), true)).toEqual(token);
    expect(unknownProject(state({ name: "Web", exists: true, key: "web", token: true }))).toBeNull();
    expect(unknownProject(state(null))).toBeNull();
  });
});
