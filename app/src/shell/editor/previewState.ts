// SPDX-License-Identifier: AGPL-3.0-or-later
// The live view's state that its widgets share (./livePreview.ts, ./tableGrid.ts): the specs from
// the core's latest parse, kept in step with edits until the next one, and the raw-source switch.
import { MapMode, StateEffect, StateField, type Transaction } from "@codemirror/state";
import type { DecoSpec } from "./specs";

/** Replaces the specs (after the core parsed the current text). */
export const setSpecs = StateEffect.define<readonly DecoSpec[]>();
/** Turns the raw-source view on or off (06 "A raw source toggle is always available"). */
export const setRaw = StateEffect.define<boolean>();

/** The specs, kept in step with edits until the core parses the new text. */
export function mapSpecs(specs: readonly DecoSpec[], tr: Transaction): readonly DecoSpec[] {
  if (!tr.docChanged) return specs;
  const out: DecoSpec[] = [];
  for (const spec of specs) {
    if (spec.type === "line") {
      const from = tr.changes.mapPos(spec.from, -1, MapMode.TrackDel);
      if (from !== null) out.push({ ...spec, from });
      continue;
    }
    const from = tr.changes.mapPos(spec.from, 1);
    const to = tr.changes.mapPos(spec.to, -1);
    if (to > from) out.push({ ...spec, from, to });
  }
  return out;
}

/** The specs as the live view has them: the core's latest, kept in step with edits since. */
export const specsField = StateField.define<readonly DecoSpec[]>({
  create: () => [],
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setSpecs)) return effect.value;
    return mapSpecs(value, tr);
  },
});
