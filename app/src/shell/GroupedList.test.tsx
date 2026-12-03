// SPDX-License-Identifier: AGPL-3.0-or-later
import { render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { groupChoices, GroupedList, ListOption } from "./GroupedList";

describe("R-3.6.54, R-3.6.98: a combobox's grouped listbox", () => {
  it("groups choices by kind, keeping each one's place in the whole list, and leaves empty groups out", () => {
    const groups = groupChoices(["n1", "t1", "n2"], [
      { key: "notes", label: "Notes", test: (c) => c.startsWith("n") },
      { key: "projects", label: "Projects", test: (c) => c.startsWith("p") },
      { key: "tasks", label: "Tasks", test: (c) => c.startsWith("t") },
    ]);
    expect(groups).toEqual([
      { key: "notes", label: "Notes", items: [{ c: "n1", i: 0 }, { c: "n2", i: 2 }] },
      { key: "tasks", label: "Tasks", items: [{ c: "t1", i: 1 }] },
    ]);
  });

  it("labels each group, and a press picks an option without taking focus", () => {
    const picked = vi.fn();
    const groups = groupChoices(["a", "b"], [{ key: "all", label: "Letters", test: () => true }]);
    render(
      <GroupedList
        id="list"
        label="Choices"
        groups={groups}
        option={({ c, i }) => (
          <ListOption
            key={c}
            id={`o-${String(i)}`}
            selected={i === 0}
            className="palette__option"
            onPick={() => {
              picked(c);
            }}
          >
            {c}
          </ListOption>
        )}
        last={<p>end</p>}
      />,
    );
    const group = within(screen.getByRole("listbox", { name: "Choices" })).getByRole("group", { name: "Letters" });
    const [first, second] = within(group).getAllByRole("option");
    expect(first).toHaveAttribute("aria-selected", "true");
    expect(second).toHaveAttribute("aria-selected", "false");
    const press = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    second?.dispatchEvent(press);
    expect(press.defaultPrevented).toBe(true);
    expect(picked).toHaveBeenCalledWith("b");
    expect(screen.getByText("end")).toBeInTheDocument();
  });
});
