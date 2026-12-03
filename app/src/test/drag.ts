// SPDX-License-Identifier: AGPL-3.0-or-later
// A drag's data as the task-list tests fake it, and the check that a row drags as a link only.
import { fireEvent } from "@testing-library/react";
import { expect } from "vitest";

/** A drag's data that records the types set on it. */
export function dragData(types: string[] = []) {
  return {
    effectAllowed: "",
    types,
    setData(type: string) {
      types.push(type);
    },
  };
}

/**
 * A row the list can't move still drags, as a link only, to be dropped onto a note's text
 * (R-3.6.100; it used to be draggable="false"): it carries no move, so no list takes it.
 */
export function expectNoMove(row: HTMLElement) {
  const data = dragData();
  fireEvent.dragStart(row, { dataTransfer: data });
  expect(data.effectAllowed).toBe("link");
  expect(data.types).not.toContain("application/x-vault-task");
}
