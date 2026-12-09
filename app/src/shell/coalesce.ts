// SPDX-License-Identifier: AGPL-3.0-or-later
// The core's change events in a burst taken in together (R-3.6.154): an agent writing many
// files, or a sync pulling them, sends one event after another, and each used to reload every
// list that read the vault. The first of a burst is taken in at once (a single change shows with
// no delay); those that come within `windowMs` after it wait and are taken in together at the end
// of the window, so the lists reload at most once per window.

/** A taker of items that hands `flush` the first at once and the rest of each `windowMs` together; `stop` drops what waits. */
export interface Coalescer<T> {
  readonly push: (item: T) => void;
  readonly stop: () => void;
}

export function coalescer<T>(flush: (items: readonly T[]) => void, windowMs: number): Coalescer<T> {
  let waiting: T[] = [];
  let timer: ReturnType<typeof setTimeout> | null = null;
  const tick = () => {
    if (waiting.length === 0) {
      // A quiet window: the next item is taken in at once again.
      timer = null;
      return;
    }
    const items = waiting;
    waiting = [];
    flush(items);
    timer = setTimeout(tick, windowMs);
  };
  return {
    push: (item) => {
      if (timer === null) {
        flush([item]);
        timer = setTimeout(tick, windowMs);
      } else waiting.push(item);
    },
    stop: () => {
      if (timer !== null) clearTimeout(timer);
      timer = null;
      waiting = [];
    },
  };
}
