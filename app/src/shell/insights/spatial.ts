// SPDX-License-Identifier: AGPL-3.0-or-later
// Moving between a graph's nodes with the arrow keys (R-3.6.125; insights §3.2: "arrows move
// between nodes, Enter opens"): the nearest node in the arrow's direction, where a node straight
// ahead beats one as near but off to the side.

export type Direction = "left" | "right" | "up" | "down";

const ARROWS: Readonly<Record<string, Direction>> = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down" };

/** The direction an arrow key moves in, or null for any other key. */
export function arrowDirection(key: string): Direction | null {
  return ARROWS[key] ?? null;
}

/**
 * The node to move to from `from` in `direction`, among the nodes at `positions` (`x, y` per
 * node; y grows downwards), or null when there is none that way. Among the nodes ahead (more
 * ahead than to the side, or, when there is none such, any node ahead at all), the one with the
 * least distance ahead plus twice its distance aside; ties go to the lower position.
 */
export function nextNode(positions: Float64Array, from: number, direction: Direction): number | null {
  return nearest(positions, from, direction, true) ?? nearest(positions, from, direction, false);
}

function nearest(positions: Float64Array, from: number, direction: Direction, cone: boolean): number | null {
  const count = positions.length / 2;
  const fx = positions[from * 2] ?? 0;
  const fy = positions[from * 2 + 1] ?? 0;
  let best: number | null = null;
  let bestScore = Infinity;
  for (let i = 0; i < count; i += 1) {
    if (i === from) continue;
    const dx = (positions[i * 2] ?? 0) - fx;
    const dy = (positions[i * 2 + 1] ?? 0) - fy;
    const [ahead, aside] = direction === "right" ? [dx, dy] : direction === "left" ? [-dx, dy] : direction === "down" ? [dy, dx] : [-dy, dx];
    if (ahead <= 0 || (cone && Math.abs(aside) > ahead)) continue;
    const score = ahead + 2 * Math.abs(aside);
    if (score < bestScore) {
      bestScore = score;
      best = i;
    }
  }
  return best;
}
