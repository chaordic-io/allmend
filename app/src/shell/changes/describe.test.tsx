// SPDX-License-Identifier: AGPL-3.0-or-later
import { render, screen } from "@testing-library/react";
import { IntlProvider } from "react-intl";
import { describe, expect, it } from "vitest";
import type { ActivityEvent, ChangeEntry, NotePath, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { ActorName, ChangeText, EVENT_LINES, EventLines, eventText, parseActor, type EventWords } from "./describe";
import { useT } from "../../i18n/useT";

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
  events: [],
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

const ev = (kind: ActivityEvent["kind"], extra: Partial<ActivityEvent> = {}): ActivityEvent => ({
  kind,
  task: "t-aaaa",
  title: "Pick hosting",
  value: null,
  blocker: null,
  blocker_title: null,
  asks: false,
  context: [],
  ...extra,
});
const words: EventWords = { who: (h) => (h.startsWith("agent:") ? `${h.slice(6)} (agent)` : h), date: (v) => `<${v}>` };

function Text({ event }: { readonly event: ActivityEvent }) {
  const t = useT();
  return <>{eventText(t, words, event)}</>;
}

describe("R-3.6.89: each event of a change worded per locale", () => {
  it.each<[ActivityEvent, string]>([
    [ev("created"), "Added “Pick hosting”"],
    [ev("removed"), "Removed “Pick hosting”"],
    [ev("completed"), "Completed “Pick hosting”"],
    [ev("reopened"), "Reopened “Pick hosting”"],
    [ev("cancelled"), "Canceled “Pick hosting”"],
    [ev("status", { value: "In review" }), "Set the status of “Pick hosting” to “In review”"],
    [ev("status"), "Cleared the status of “Pick hosting”"],
    [ev("assigned", { value: "agent:claude" }), "Assigned “Pick hosting” to claude (agent)"],
    [ev("unassigned", { value: "sam" }), "Unassigned sam from “Pick hosting”"],
    [ev("blocker_added", { blocker: "t-dns1", blocker_title: "Which domain?" }), "Made “Pick hosting” wait on “Which domain?”"],
    [ev("blocker_added", { blocker: "t-dns1", blocker_title: "Which domain?", asks: true }), "Asked for a decision: “Which domain?”"],
    [ev("blocker_removed", { blocker: "t-gone" }), "Removed “t-gone” as a blocker of “Pick hosting”"],
    [ev("due", { value: "2026-12-04" }), "Set the due date of “Pick hosting” to <2026-12-04>"],
    [ev("due"), "Removed the due date of “Pick hosting”"],
    [ev("outcome"), "Wrote the outcome of “Pick hosting”"],
    [ev("context", { context: ["[[Venues]]", "Call before noon"] }), "Gave “Pick hosting” context: 2 items"],
    [ev("context", { context: ["[[Venues]]"] }), "Gave “Pick hosting” context: 1 item"],
    [ev("edited"), "Edited “Pick hosting”"],
    [ev("claimed"), "Took “Pick hosting”"],
    [ev("released"), "Released “Pick hosting”"],
    // A task without a title (a claim whose versions can't be read) is named by its id.
    [ev("claimed", { title: "" }), "Took “t-aaaa”"],
  ])("%j", (event, text) => {
    wrap(<Text event={event} />);
    expect(screen.getByText(text)).toBeInTheDocument();
  });

  it(`shows at most ${String(EVENT_LINES)} lines, then counts the rest`, () => {
    const events = Array.from({ length: EVENT_LINES + 3 }, (_, i) => ev("created", { title: `T${String(i)}` }));
    wrap(<EventLines events={events} words={words} />);
    const items = screen.getAllByRole("listitem");
    expect(items).toHaveLength(EVENT_LINES + 1);
    expect(items.at(-1)).toHaveTextContent("and 3 more changes");
    expect(screen.queryByText("Added “T5”")).toBeNull();
  });

  it("shows exactly the limit with no count, and nothing for no events", () => {
    const events = Array.from({ length: EVENT_LINES }, (_, i) => ev("created", { title: `T${String(i)}` }));
    const { unmount } = wrap(<EventLines events={events} words={words} />);
    expect(screen.getAllByRole("listitem")).toHaveLength(EVENT_LINES);
    unmount();
    const { container } = wrap(<EventLines events={[]} words={words} />);
    expect(container).toBeEmptyDOMElement();
  });

  it("marks a question for a person by more than colour", () => {
    wrap(<EventLines events={[ev("blocker_added", { blocker_title: "Which domain?", asks: true })]} words={words} />);
    expect(screen.getByRole("listitem")).toHaveClass("change__event--asks");
  });
});
