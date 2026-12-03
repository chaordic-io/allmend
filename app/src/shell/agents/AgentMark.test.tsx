// SPDX-License-Identifier: AGPL-3.0-or-later
import { render } from "@testing-library/react";
import { IntlProvider } from "react-intl";
import { describe, expect, it } from "vitest";
import en from "../../i18n/locales/en-US.json";
import { Avatar } from "../tasks/TaskRowView";
import { AgentGlyph, AgentMark } from "./AgentMark";

const markup = (node: React.ReactNode) => {
  const { container } = render(
    <IntlProvider locale="en-US" messages={en}>
      {node}
    </IntlProvider>,
  );
  return container.querySelector("svg")?.innerHTML;
};

describe("R-3.6.68: one agent mark everywhere", () => {
  it("draws a task row's agent avatar as the cards' and the feed's mark", () => {
    const glyph = markup(<AgentGlyph />);
    expect(glyph).toContain("<rect");
    expect(markup(<Avatar handle="agent:claude" />)).toBe(glyph);
    expect(markup(<AgentMark name="Claude" color="teal" />)).toBe(glyph);
  });
});
