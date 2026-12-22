// SPDX-License-Identifier: AGPL-3.0-or-later
import { useEffect, useState } from "react";
import { toCoreError, type CoreError } from "../core/errors";

export type Load<T, E = CoreError> =
  | { readonly status: "loading" }
  | { readonly status: "ready"; readonly value: T }
  | { readonly status: "error"; readonly error: E };

/**
 * Runs `load` whenever a dependency changes. A reload keeps showing the current value until the
 * new one arrives; an answer that arrives after a newer request is dropped. A rejection is kept
 * as `toError` reads it: the core's error by default, the shell's for its own commands.
 */
export function useLoad<T, E = CoreError>(load: () => Promise<T>, deps: readonly unknown[], toError: (raw: unknown) => E = toCoreError as (raw: unknown) => E): Load<T, E> {
  const [state, setState] = useState<Load<T, E>>({ status: "loading" });
  useEffect(() => {
    let current = true;
    load().then(
      (value) => {
        if (current) setState({ status: "ready", value });
      },
      (raw: unknown) => {
        if (current) setState({ status: "error", error: toError(raw) });
      },
    );
    return () => {
      current = false;
    };
    // The caller lists what `load` depends on.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- deps are the caller's, as in useEffect
  }, deps);
  return state;
}
