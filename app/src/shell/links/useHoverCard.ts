// SPDX-License-Identifier: AGPL-3.0-or-later
// When the preview card shows and goes (R-3.6.97; WCAG 1.4.13): for the note editor's chips and
// a task title's chips. It shows for a link after a hover's pause or at once (the cursor resting,
// focus), stays while the pointer is over it, goes a moment after the pointer or the cursor left
// unless the pointer is over it by then, and goes on any scroll (it was placed once, by its link).
import { useCallback, useEffect, useRef, useState } from "react";
import type { LinkRef } from "../../core/types";
import { CARD_DELAY_MS, type CardAnchor } from "../editor/linkCard";

/** How long the card waits after the pointer leaves, so it can move onto the card (WCAG 1.4.13). */
export const CARD_LEAVE_MS = 300;

/** The card shown: its link, where it goes, and what asked for it. */
export interface CardRequest<S extends string> {
  readonly link: LinkRef;
  readonly anchor: CardAnchor;
  readonly source: S;
}

export interface HoverCard<S extends string> {
  readonly card: CardRequest<S> | null;
  /** Shows a card now (or none). */
  readonly setCard: (next: CardRequest<S> | null) => void;
  /** Shows the card for `link` below `element` after a hover's pause. */
  readonly hover: (link: LinkRef, element: HTMLElement, source: S) => void;
  /** What asked for the card is gone (the pointer left the chip, the cursor or focus the link). */
  readonly leave: (source: S) => void;
  /** The pointer entered or left the card itself. */
  readonly pointer: (over: boolean) => void;
  /** Escape: closes the card; false when none is shown. */
  readonly close: () => boolean;
}

export function useHoverCard<S extends string>(): HoverCard<S> {
  const [card, setCardState] = useState<CardRequest<S> | null>(null);
  const shown = useRef<S | null>(null);
  const over = useRef(false);
  const leaving = useRef<ReturnType<typeof setTimeout> | null>(null);
  const hovering = useRef<ReturnType<typeof setTimeout> | null>(null);
  const clear = (timer: { current: ReturnType<typeof setTimeout> | null }) => {
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = null;
  };
  const setCard = useCallback((next: CardRequest<S> | null) => {
    clear(leaving);
    shown.current = next?.source ?? null;
    if (next === null) over.current = false;
    setCardState(next);
  }, []);
  const away = useCallback(
    (source: S | "card") => {
      if (source !== "card" && shown.current !== source) return;
      clear(leaving);
      leaving.current = setTimeout(() => {
        leaving.current = null;
        if (!over.current) setCard(null);
      }, CARD_LEAVE_MS);
    },
    [setCard],
  );
  const leave = useCallback(
    (source: S) => {
      clear(hovering);
      away(source);
    },
    [away],
  );
  const hover = useCallback(
    (link: LinkRef, element: HTMLElement, source: S) => {
      clear(hovering);
      hovering.current = setTimeout(() => {
        hovering.current = null;
        if (!element.isConnected) return;
        const box = element.getBoundingClientRect();
        setCard({ link, anchor: { left: box.left, top: box.top, bottom: box.bottom }, source });
      }, CARD_DELAY_MS);
    },
    [setCard],
  );
  const pointer = useCallback(
    (isOver: boolean) => {
      over.current = isOver;
      if (!isOver) away("card");
    },
    [away],
  );
  const close = useCallback((): boolean => {
    if (shown.current === null) return false;
    setCard(null);
    return true;
  }, [setCard]);
  // The card is placed once, below its link: a scroll anywhere would leave it behind, so it goes.
  useEffect(() => {
    if (card === null) return;
    const onScroll = () => {
      setCard(null);
    };
    window.addEventListener("scroll", onScroll, true);
    return () => {
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [card, setCard]);
  useEffect(
    () => () => {
      clear(leaving);
      clear(hovering);
    },
    [],
  );
  return { card, setCard, hover, leave, pointer, close };
}
