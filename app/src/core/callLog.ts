// SPDX-License-Identifier: AGPL-3.0-or-later
// A log of the calls into the core, for the performance harness only (perf.e2e.ts): how many
// calls, and which, one action makes the core answer, and how long each took to answer. Off
// unless the page has an array at `window.__allmendCoreCalls` (the harness puts one there); while
// it is off, a call costs one property read. The core's events are logged too (`event:<kind>`),
// since an outside change starts with one.
import type { CoreApi } from "./api";

/** The page global the harness sets to an array to turn the log on. */
export const CALL_LOG = "__allmendCoreCalls";

/** One call: the method (or `event:<kind>`), when it was made and answered (page clock, ms). */
export interface LoggedCall {
  readonly method: string;
  readonly start: number;
  /** When the answer came (page clock, ms); null while it is being answered. */
  end: number | null;
  /** Whether it failed. */
  failed?: boolean;
}

type Host = Record<string, unknown>;

const logOf = (host: Host): LoggedCall[] | null => {
  const log = host[CALL_LOG];
  return Array.isArray(log) ? (log as LoggedCall[]) : null;
};

/** `core`, with each call and event logged while `host[CALL_LOG]` is an array. */
export function logCalls(core: CoreApi, host: Host = globalThis, clock: () => number = () => performance.now()): CoreApi {
  const wrapped = new Map<PropertyKey, unknown>();
  return new Proxy(core, {
    get(target, property, receiver) {
      const value: unknown = Reflect.get(target, property, receiver);
      if (typeof value !== "function" || typeof property !== "string") return value;
      const known = wrapped.get(property);
      if (known !== undefined) return known;
      const fn =
        property === "subscribe"
          ? (listener: Parameters<CoreApi["subscribe"]>[0]) =>
              target.subscribe((event) => {
                const at = clock();
                logOf(host)?.push({ method: `event:${event.kind}`, start: at, end: at });
                listener(event);
              })
          : (...args: unknown[]) => {
              const method = Reflect.get(target, property, receiver) as (...a: unknown[]) => unknown;
              const log = logOf(host);
              if (log === null) return method.apply(target, args);
              const entry: LoggedCall = { method: property, start: clock(), end: null };
              log.push(entry);
              const result = method.apply(target, args);
              if (result instanceof Promise) {
                result.then(
                  () => {
                    entry.end = clock();
                  },
                  () => {
                    entry.end = clock();
                    entry.failed = true;
                  },
                );
              } else entry.end = clock();
              return result;
            };
      wrapped.set(property, fn);
      return fn;
    },
  });
}
