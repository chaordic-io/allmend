// SPDX-License-Identifier: AGPL-3.0-or-later
// What a place shown in a pane knows of it (R-3.6.107): the pane's id (print registers per pane,
// R-3.6.52), the id its page heading takes (two panes show two headings, each named by its own),
// and how its tab remembers the cursor's line when its note closes. Outside the panes (a
// component under test) it is the one main area.
import { createContext, use } from "react";

export interface PaneInfo {
  readonly id: string;
  /** The `id` of the shown page's `h1`, which its section is labelled by. */
  readonly headingId: string;
  /** Whether this is the active pane (the only one outside a split). */
  readonly active: boolean;
  /**
   * Whether the tab is shown; false for a tab kept drawn but hidden (R-3.6.109), whose loads wait
   * until it is shown again (R-3.6.154).
   */
  readonly shown: boolean;
  /** The note shown closes with its cursor on `line`: the tab opens there again. */
  readonly leave: (line: number) => void;
}

/** The first pane's heading id, as the app has always had it. */
export const MAIN_HEADING_ID = "section-title";

const PaneContext = createContext<PaneInfo>({ id: "main", headingId: MAIN_HEADING_ID, active: true, shown: true, leave: () => undefined });

export const PaneProvider = PaneContext.Provider;

/** `base` made unique per pane, as the heading id is: the first pane's is `base` itself. */
export function paneScopedId(base: string, pane: PaneInfo): string {
  return base + pane.headingId.slice(MAIN_HEADING_ID.length);
}

export function usePane(): PaneInfo {
  return use(PaneContext);
}
