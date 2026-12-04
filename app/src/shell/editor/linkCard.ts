// SPDX-License-Identifier: AGPL-3.0-or-later
// The preview card's triggers in the editor (R-3.6.97; docs/proposals/friendlier-linking.md §3.3):
// 400 ms of hover on a chip, or of the cursor resting inside or beside a link, asks for the card;
// Escape closes it; Mod+Enter opens the link at the cursor. The card itself is React's (it lives
// outside the editor's shadow root and never takes focus); this only says when and for what.
import { type Extension, Prec } from "@codemirror/state";
import { type EditorView, keymap, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import type { LinkRef } from "../../core/types";
import { linkAt, linkOf, type LinkSpec } from "./livePreview";

/**
 * How long a hover or a resting cursor waits before the card shows: 250 ms (R-3.6.97; step 12k,
 * the owner's question 1 on the earlier 400 ms, taken as recommended: assumed 2026-12-04, not
 * confirmed; decision 2026-12-04-step-12k-owner-questions-taken-as-recommended). Closing still
 * waits CARD_LEAVE_MS. To go back: set 400 here and in the spec.
 */
export const CARD_DELAY_MS = 250;

/** Where the card goes: below this box, in the viewport's coordinates. */
export interface CardAnchor {
  readonly left: number;
  readonly top: number;
  readonly bottom: number;
}

export interface LinkCardHooks {
  /** Show the card for `link` below `anchor`; `source` says what asked for it. */
  readonly show: (link: LinkRef, anchor: CardAnchor, source: "hover" | "cursor") => void;
  /** The pointer left the chip (the card stays while the pointer is over it) or the cursor left the link. */
  readonly leave: (source: "hover" | "cursor") => void;
  /** Escape: closes the card; false when none is open, so Escape does what it did. */
  readonly close: () => boolean;
  /** Mod+Enter on a link (R-3.6.97). */
  readonly open: (link: LinkRef) => void;
}

const refOf = (spec: LinkSpec): LinkRef => spec.link;

/** The card's triggers, with `hooks` from the editor's host. */
export function linkCard(hooks: LinkCardHooks): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      hover: ReturnType<typeof setTimeout> | null = null;
      rest: ReturnType<typeof setTimeout> | null = null;
      /** The link the resting cursor's card is for, so moving within it doesn't ask again. */
      resting: LinkSpec | null = null;
      readonly view: EditorView;
      constructor(view: EditorView) {
        this.view = view;
      }
      update(u: ViewUpdate) {
        if (!u.selectionSet && !u.docChanged && !u.focusChanged) return;
        const sel = u.state.selection.main;
        const spec = u.view.hasFocus && sel.empty ? linkAt(u.state, sel.head) : null;
        if (spec !== null && this.resting !== null && spec.from === this.resting.from && spec.to === this.resting.to && !u.docChanged) return;
        this.clearRest();
        if (this.resting !== null) {
          this.resting = null;
          hooks.leave("cursor");
        }
        if (spec === null) return;
        this.rest = setTimeout(() => {
          this.rest = null;
          // The anchor is the link's start: measured once the editor has drawn the unfolded link.
          const at = this.view.coordsAtPos(spec.from);
          if (at === null) return;
          this.resting = spec;
          hooks.show(refOf(spec), { left: at.left, top: at.top, bottom: at.bottom }, "cursor");
        }, CARD_DELAY_MS);
      }
      clearRest() {
        if (this.rest !== null) clearTimeout(this.rest);
        this.rest = null;
      }
      clearHover() {
        if (this.hover !== null) clearTimeout(this.hover);
        this.hover = null;
      }
      destroy() {
        this.clearRest();
        this.clearHover();
      }
    },
    {
      eventHandlers: {
        mouseover(event) {
          const chip = event.target instanceof Element ? event.target.closest<HTMLElement>(".cm-link-chip") : null;
          if (chip === null) return;
          this.clearHover();
          this.hover = setTimeout(() => {
            this.hover = null;
            const link = linkOf(chip);
            if (link === null || !chip.isConnected) return;
            const box = chip.getBoundingClientRect();
            hooks.show(link, { left: box.left, top: box.top, bottom: box.bottom }, "hover");
          }, CARD_DELAY_MS);
        },
        mouseout(event) {
          const chip = event.target instanceof Element ? event.target.closest(".cm-link-chip") : null;
          if (chip === null || (event.relatedTarget instanceof Node && chip.contains(event.relatedTarget))) return;
          this.clearHover();
          hooks.leave("hover");
        },
      },
    },
  );
  // Above the default keymap, whose Mod-Enter inserts a blank line: that still runs off a link.
  const keys = Prec.high(
    keymap.of([
      { key: "Escape", run: () => hooks.close() },
      {
        key: "Mod-Enter",
        run: (view) => {
          const sel = view.state.selection.main;
          const spec = sel.empty ? linkAt(view.state, sel.head) : null;
          if (spec === null) return false;
          hooks.open(refOf(spec));
          return true;
        },
      },
    ]),
  );
  return [plugin, keys];
}

