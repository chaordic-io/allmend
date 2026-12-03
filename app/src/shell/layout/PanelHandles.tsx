// SPDX-License-Identifier: AGPL-3.0-or-later
// The handles on the sidebar's edge (R-3.6.150) and on the note's side panel's edge (R-3.6.151):
// ./ResizeHandle.tsx's separator, each width kept per device (./panelWidths.ts). During a drag the
// grid's columns change on the element itself; at its end the width is kept and drawn through the
// panel's CSS variable, which keeps it within the panel's limits as the window changes (and, for the
// side panel, as the note's width changes: its widest leaves the note's text room).
import { useCallback, useState } from "react";
import { useT } from "../../i18n/useT";
import { clampWidth, defaultWidth, laidOutWidth, NOTE_GAP, PANEL_LIMITS, panelBounds, setWidth, useElementWidth, useKeptWidth, useWindowWidth, type Panel } from "./panelWidths";
import { ResizeHandle } from "./ResizeHandle";

/** `room`: the element the panel's widest is measured against (the note, for the side panel), if any. */
function useHandle(panel: Panel, room: HTMLElement | null = null) {
  const kept = useKeptWidth(panel);
  // Rendered again when the window (or the note) changes size, so the value and limits it says
  // follow the panel's drawn width (the stylesheet clamps it) and the next arrow starts there.
  const windowWidth = useWindowWidth();
  const roomWidth = useElementWidth(room);
  return {
    value: clampWidth(panel, kept ?? defaultWidth(panel, windowWidth), windowWidth, roomWidth),
    bounds: () => panelBounds(panel, window.innerWidth, laidOutWidth(room)),
    step: PANEL_LIMITS[panel].step,
    commit: (width: number) => {
      setWidth(panel, clampWidth(panel, width, window.innerWidth, laidOutWidth(room)));
    },
    reset: () => {
      setWidth(panel, null);
    },
  };
}

/** The sidebar's edge: dragged right, the sidebar is wider (R-3.6.150). Inside `.app`, beside the sidebar. */
export function SidebarHandle() {
  const t = useT();
  const handle = useHandle("sidebar");
  return (
    <ResizeHandle
      {...handle}
      className="sidebar-handle"
      label={t("pane.resizeSidebar")}
      measure={(element) => element.parentElement?.getBoundingClientRect() ?? null}
      fromPointer={(x, box) => Math.round(x - box.left)}
      preview={(width, element) => {
        const app = element.parentElement;
        if (app !== null) app.style.gridTemplateColumns = `${String(width)}px minmax(0, 1fr)`;
        element.style.left = `${String(width)}px`;
      }}
      unpreview={(element) => {
        element.parentElement?.style.removeProperty("grid-template-columns");
        element.style.removeProperty("left");
      }}
    />
  );
}

/** Half the gap between the note and its side panel, which the handle fills (styles.css `.note`). */
const NOTE_GAP_HALF = NOTE_GAP / 2;

/**
 * The note's side panel's edge: dragged left, the panel is wider (R-3.6.151). Inside `.note`,
 * between its columns; the panel's widest is measured from the note, leaving its text room.
 */
export function NoteSideHandle() {
  const t = useT();
  const [note, setNote] = useState<HTMLElement | null>(null);
  const attach = useCallback((element: HTMLDivElement | null) => {
    setNote(element?.parentElement ?? null);
  }, []);
  const handle = useHandle("noteSide", note);
  return (
    <ResizeHandle
      {...handle}
      ref={attach}
      className="note__resize"
      label={t("pane.resizeSide")}
      leftGrows
      measure={(element) => element.parentElement?.getBoundingClientRect() ?? null}
      fromPointer={(x, box) => Math.round(box.right - x - NOTE_GAP_HALF)}
      preview={(width, element) => {
        const note = element.parentElement;
        if (note !== null) note.style.gridTemplateColumns = `minmax(0, 1fr) auto ${String(width)}px`;
      }}
      unpreview={(element) => {
        element.parentElement?.style.removeProperty("grid-template-columns");
      }}
    />
  );
}
