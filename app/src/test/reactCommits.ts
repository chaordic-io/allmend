// SPDX-License-Identifier: AGPL-3.0-or-later
// React's commits, counted in tests: a DevTools hook (React DOM reports each commit to one when it
// is there before React DOM loads, so this file is the first setup file, vite.config.ts). It
// counts every commit (settle() waits until there are none: ./settle.ts) and, while `counting`,
// the components each commit rendered, by name (a memoised task row renders again only when what
// it shows changed: R-3.6.154). Only the fibers React touched in a commit are walked: a subtree
// whose child pointer did not change was not visited (the DevTools' own rule).

interface Fiber {
  readonly tag: number;
  readonly flags: number;
  readonly type: unknown;
  readonly child: Fiber | null;
  readonly sibling: Fiber | null;
  readonly alternate: Fiber | null;
}

/** Function, class, forwardRef, memo and simple memo components. */
const COMPONENT = new Set([0, 1, 11, 14, 15]);
/** React's PerformedWork flag: the component rendered in this commit. */
const PERFORMED_WORK = 1;

const state = { commits: 0, counting: false, rendered: new Map<string, number>() };

function nameOf(fiber: Fiber): string {
  const type = fiber.type as { displayName?: string; name?: string; type?: { displayName?: string; name?: string }; render?: { name?: string } } | null;
  return type?.displayName ?? type?.name ?? type?.type?.displayName ?? type?.type?.name ?? type?.render?.name ?? "(anonymous)";
}

function walk(next: Fiber, prev: Fiber | null): void {
  if (prev !== null && next.child === prev.child) return;
  for (let child = next.child; child !== null; child = child.sibling) {
    const before = child.alternate;
    if (COMPONENT.has(child.tag) && (before === null || (child.flags & PERFORMED_WORK) !== 0)) {
      const name = nameOf(child);
      state.rendered.set(name, (state.rendered.get(name) ?? 0) + 1);
    }
    walk(child, before);
  }
}

const global = globalThis as { __REACT_DEVTOOLS_GLOBAL_HOOK__?: unknown };
if (global.__REACT_DEVTOOLS_GLOBAL_HOOK__ === undefined) {
  let renderers = 0;
  global.__REACT_DEVTOOLS_GLOBAL_HOOK__ = {
    supportsFiber: true,
    renderers: new Map(),
    inject: () => ++renderers,
    onScheduleFiberRoot: () => undefined,
    onCommitFiberRoot: (_id: number, root: { current: Fiber }) => {
      state.commits += 1;
      if (state.counting) walk(root.current, root.current.alternate);
    },
    onCommitFiberUnmount: () => undefined,
    onPostCommitFiberRoot: () => undefined,
    checkDCE: () => undefined,
  };
}

/** Commits so far, in this test file's worker. */
export function commitCount(): number {
  return state.commits;
}

/** Counts the components rendered while `run` runs (and its act settles): name to times. */
export async function renderedDuring(run: () => Promise<void> | void): Promise<ReadonlyMap<string, number>> {
  state.rendered = new Map();
  state.counting = true;
  try {
    await run();
  } finally {
    state.counting = false;
  }
  return state.rendered;
}
