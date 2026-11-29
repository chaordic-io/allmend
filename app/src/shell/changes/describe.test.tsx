import { render, screen } from "@testing-library/react";
import { IntlProvider } from "react-intl";
import { describe, expect, it } from "vitest";
import type { ChangeEntry, NotePath, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { ActorName, ChangeText, parseActor } from "./describe";

const wrap = (node: React.ReactNode) => render(<IntlProvider locale="en-US" messages={en}>{node}</IntlProvider>);
const entry = (op: ChangeEntry["op"]): ChangeEntry => ({
  id: "c",
  vault: "v" as VaultId,
  actor: "app",
  at: "2026-11-25T10:00:00Z",
  op,
  paths: ["a.md" as NotePath],
  undoable: true,
  reviewed: true,
  overwrote: null,
});

describe("R-3.6.23: changes worded per locale from the core's structure", () => {
  it.each<[ChangeEntry["op"], string]>([
    ["create", "Created a.md"],
    ["modify", "Edited a.md"],
    ["delete", "Deleted a.md"],
    ["rename", "Renamed a.md"],
  ])("%s", (op, text) => {
    wrap(<ChangeText entry={entry(op)} />);
    expect(screen.getByText(text)).toBeInTheDocument();
  });

  it.each([
    ["user:me", "me"],
    ["device:Phone", "Phone (device)"],
    ["agent:Claude", "Claude (agent)"],
    ["app", "This app"],
    ["cli", "Command line"],
    ["system", "Automatic upkeep"],
    ["external", "Another app"],
  ])("names %s", (actor, text) => {
    wrap(<ActorName actor={actor} />);
    expect(screen.getByText(text)).toBeInTheDocument();
  });

  it("splits actor strings at the first colon only", () => {
    expect(parseActor("agent:a:b")).toEqual({ kind: "agent", name: "a:b" });
    expect(parseActor("app")).toEqual({ kind: "app", name: "" });
  });
});
