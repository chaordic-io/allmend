// SPDX-License-Identifier: AGPL-3.0-or-later
// What a field that searches as it is typed searches for (R-3.6.154; step 12k, the owner's
// question 2 taken as recommended: assumed 2026-12-04, not confirmed; decision
// 2026-12-04-step-12k-owner-questions-taken-as-recommended). No fixed pause after the typing
// (it was 120 ms): the text is searched at once when no search is running, so a fast search shows
// its hits with the key that asked; while a search runs, the field waits for it and then searches
// the text as it is then, so a slow search is never asked again for every key.
// To go back to a fixed pause: return a timer's text here, as useSettled did (git history).
import { useCallback, useState } from "react";
import { toCoreError, type CoreError } from "../../core/errors";
import type { Load } from "../useLoad";

export interface SearchAsTyped {
  /** The text to search now. */
  readonly settled: string;
  /** Tells whether the search for `settled` has answered: call it after each render's load. */
  readonly answered: (answered: boolean) => void;
}

/** `text` to search: at once while no search runs, else once the running one has answered. */
export function useSearchAsTyped(text: string): SearchAsTyped {
  const [state, setState] = useState<{ readonly settled: string; readonly busy: boolean }>({ settled: text, busy: false });
  let settled = state.settled;
  if (!state.busy && settled !== text) {
    // Nothing running: this text is searched now (state kept from render to render, as React's
    // derived state: set during render, React renders again at once with it).
    settled = text;
    setState({ settled: text, busy: false });
  }
  const answered = useCallback((done: boolean) => {
    setState((s) => (s.busy === !done ? s : { ...s, busy: !done }));
  }, []);
  return { settled, answered };
}

/**
 * What a load answered, or the error it failed with, and the `key` (the text) it answers: a
 * reload keeps the earlier answer until the new one arrives (../useLoad.ts), so a caller tells
 * `answered` whether the answer is for the text it searches now.
 */
export type Answer<T> = { readonly key: string } & ({ readonly ok: true; readonly value: T } | { readonly ok: false; readonly error: CoreError });

/** `load`, tagged with the `key` it answers, its failure an answer too. */
export function answer<T>(key: string, load: Promise<T>): Promise<Answer<T>> {
  return load.then(
    (value) => ({ key, ok: true as const, value }),
    (raw: unknown) => ({ key, ok: false as const, error: toCoreError(raw) }),
  );
}

/** Whether `load` has answered `key`: a reload keeps the earlier answer until the new one arrives. */
export function answered<T>(load: Load<Answer<T>>, key: string): boolean {
  return load.status === "ready" && load.value.key === key;
}
