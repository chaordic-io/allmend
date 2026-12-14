// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.106: note embeds drawn read-only by the renderer print shares (./ReadOnlyNote.tsx): the
// frame's header and "Open", a double-click, a heading's section, missing notes and headings,
// nested embeds, cycles and deeper embeds as chips, the size cap, nothing editable inside, links
// that open from the embedded note, a new revision asked again; and, over random embed trees,
// one frame per drawn note, nested as deep as the tree and never deeper than three.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import fc from "fast-check";
import { IntlProvider } from "react-intl";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import type { Embed, LinkRef, NotePath, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createFakeCore, noteEmbed, type FakeCore } from "../../test/fakeCore";
import { coreParse } from "../../test/coreParse";
import { EmbedView, FetchedEmbed, ReadOnlyEnvProvider, ReadOnlyNote, type EmbedSpec, type ReadOnlyEnv } from "./ReadOnlyNote";

const V = "v" as VaultId;
const HOST = "Host.md" as NotePath;
const spec = (target: string, heading: string | null = null): EmbedSpec => ({ link: { kind: "embed", syntax: "wiki", target }, heading, text: null });
const label = (title: string) => en["embed.label"].replace("{title}", title);

function env(extra: Partial<ReadOnlyEnv> = {}): ReadOnlyEnv {
  return { vault: V, print: false, revision: 1, onOpenPdf: vi.fn(), openNote: vi.fn(), openLink: vi.fn(), ...extra };
}

function show(node: React.ReactNode, core: FakeCore = createFakeCore(), e: ReadOnlyEnv = env()) {
  return render(
    <IntlProvider locale="en-US" messages={en}>
      <CoreProvider core={core}>
        <ReadOnlyEnvProvider value={e}>{node}</ReadOnlyEnvProvider>
      </CoreProvider>
    </IntlProvider>,
  );
}

afterEach(() => {
  cleanup();
});

describe("R-3.6.106: an embedded note", () => {
  it("is a group named for the note, its text read-only, with Open to its top", async () => {
    const e = env();
    show(<EmbedView from={HOST} spec={spec("Plan")} embed={noteEmbed("Plan.md", "Plan", "Intro **bold**.\n\n- [x] Done thing\n")} />, undefined, e);
    const group = screen.getByRole("group", { name: label("Plan") });
    expect(within(group).getByText("bold")).toHaveClass("cm-strong");
    // A checkbox shows its state but is no control (R-3.6.106: read-only).
    expect(within(group).queryByRole("checkbox")).toBeNull();
    expect(within(group).getByRole("img", { name: en["print.checked"] })).toBeInTheDocument();
    expect(group.querySelector("[contenteditable=true], input, textarea")).toBeNull();
    fireEvent.click(within(group).getByRole("button", { name: en["embed.open"] }));
    expect(e.openNote).toHaveBeenCalledWith("Plan.md", undefined);
    await act(() => Promise.resolve());
  });

  it("names a section `Title › Heading` and opens at its heading's line; a double-click opens it too, but not on a link", () => {
    const e = env();
    const embed = noteEmbed("Plan.md", "Plan", "Ship it, see [[Spec]].\n", { heading: "Goals", line: 8, start_line: 10, link_states: [{ kind: "note", path: "projects/Spec.md" as NotePath, title: "Spec", heading_found: null }] });
    show(<EmbedView from={HOST} spec={spec("Plan", "goals")} embed={embed} />, undefined, e);
    const group = screen.getByRole("group", { name: label("Plan › Goals") });
    fireEvent.doubleClick(within(group).getByText("Ship it, see", { exact: false }));
    expect(e.openNote).toHaveBeenCalledWith("Plan.md", 8);
    // A link in it opens as written in the embedded note, on a click.
    const link = within(group).getByRole("link", { name: en["link.chip.note"].replace("{text}", "Spec") });
    fireEvent.doubleClick(link);
    expect(e.openNote).toHaveBeenCalledTimes(1);
    fireEvent.click(link);
    expect(e.openLink).toHaveBeenCalledWith("Plan.md", { kind: "note", syntax: "wiki", target: "Spec" } satisfies LinkRef);
  });

  it("says a missing note isn't in this vault, and a missing heading isn't in its note, with Open to the note", () => {
    const e = env();
    show(
      <>
        <EmbedView from={HOST} spec={spec("Nowhere")} embed={{ kind: "missing" }} />
        <EmbedView from={HOST} spec={spec("Plan", "Budget")} embed={{ kind: "missing_heading", path: "Plan.md" as NotePath, title: "Plan", heading: "Budget" }} />
      </>,
      undefined,
      e,
    );
    const missing = screen.getByRole("group", { name: label("Nowhere") });
    expect(missing).toHaveTextContent("“Nowhere” isn’t in this vault");
    expect(within(missing).queryByRole("button")).toBeNull();
    const heading = screen.getByRole("group", { name: label("Plan › Budget") });
    expect(heading).toHaveTextContent("“Budget” isn’t in “Plan”");
    fireEvent.click(within(heading).getByRole("button", { name: en["embed.open"] }));
    expect(e.openNote).toHaveBeenCalledWith("Plan.md", undefined);
  });

  it("draws the embeds inside it nested; a cycle and a deeper one are chips that say why", () => {
    const e = env();
    const c = noteEmbed("C.md", "C", "![[A]]\n![[D]]\n", {
      embeds: [
        { line: 1, embed: { kind: "cycle", path: "A.md" as NotePath, title: "A" } },
        { line: 2, embed: { kind: "too_deep", path: "D.md" as NotePath, title: "D" } },
      ],
    });
    const b = noteEmbed("B.md", "B", "Before\n![[C]]\nAfter\n", { embeds: [{ line: 2, embed: c }] });
    const a = noteEmbed("A.md", "A", "![[B]]\n", { embeds: [{ line: 1, embed: b }] });
    show(<EmbedView from={HOST} spec={spec("A")} embed={a} />, undefined, e);
    const outer = screen.getByRole("group", { name: label("A") });
    const inner = within(outer).getByRole("group", { name: label("B") });
    const innermost = within(inner).getByRole("group", { name: label("C") });
    expect(within(inner).getByText("After")).toBeInTheDocument();
    const above = within(innermost).getByRole("link", { name: `${en["link.chip.note"].replace("{text}", "A")}, ${en["embed.above"]}` });
    expect(above).toHaveTextContent(en["embed.above"]);
    expect(within(innermost).getByRole("link", { name: `${en["link.chip.note"].replace("{text}", "D")}, ${en["embed.tooDeep"]}` })).toBeInTheDocument();
    fireEvent.click(above);
    expect(e.openLink).toHaveBeenCalledWith("C.md", { kind: "embed", syntax: "wiki", target: "A" });
  });

  it("shows at most its cut lines, then \"Show the rest in the note\", which opens the note after them", () => {
    const e = env();
    const text = Array.from({ length: 300 }, (_, i) => `Line ${String(i + 1)}\n`).join("");
    show(<EmbedView from={HOST} spec={spec("Long")} embed={noteEmbed("Long.md", "Long", text, { truncated: true, start_line: 3 })} />, undefined, e);
    const group = screen.getByRole("group", { name: label("Long") });
    expect(group.querySelectorAll(".cm-line")).toHaveLength(300);
    fireEvent.click(within(group).getByRole("button", { name: en["embed.more"] }));
    expect(e.openNote).toHaveBeenCalledWith("Long.md", 303);
  });

  it("on paper has no buttons and marks a cut embed with an ellipsis", () => {
    show(<EmbedView from={HOST} spec={spec("Long")} embed={noteEmbed("Long.md", "Long", "x\n", { truncated: true })} />, undefined, env({ print: true }));
    const group = screen.getByRole("group", { name: label("Long") });
    expect(within(group).queryByRole("button")).toBeNull();
    expect(group).toHaveTextContent("…");
  });
});

describe("R-3.6.106: an embed asked of the core", () => {
  it("is marked loading until the core answers, then drawn; a new revision asks again, so it follows its note", async () => {
    const core = createFakeCore();
    core.data.embeds["Plan"] = noteEmbed("Plan.md", "Plan", "Old text\n");
    const embed = vi.spyOn(core, "embed");
    const view = show(<FetchedEmbed from={HOST} spec={spec("Plan")} />, core);
    expect(document.querySelector(".note-embed--loading")).not.toBeNull();
    await waitFor(() => {
      expect(screen.getByText("Old text")).toBeInTheDocument();
    });
    expect(embed).toHaveBeenCalledWith(V, HOST, { kind: "embed", syntax: "wiki", target: "Plan", heading: null });
    core.data.embeds["Plan"] = noteEmbed("Plan.md", "Plan", "New text\n");
    view.rerender(
      <IntlProvider locale="en-US" messages={en}>
        <CoreProvider core={core}>
          <ReadOnlyEnvProvider value={env({ revision: 2 })}>
            <FetchedEmbed from={HOST} spec={spec("Plan")} />
          </ReadOnlyEnvProvider>
        </CoreProvider>
      </IntlProvider>,
    );
    await waitFor(() => {
      expect(screen.getByText("New text")).toBeInTheDocument();
    });
    expect(embed).toHaveBeenCalledTimes(2);
  });

  it("says why when the core can't answer", async () => {
    const core = createFakeCore();
    core.failNext("embed", new CoreError("io", "disk"));
    show(<FetchedEmbed from={HOST} spec={spec("Plan")} />, core);
    await waitFor(() => {
      expect(screen.getByText(/Couldn’t show “Plan”\./u)).toBeInTheDocument();
    });
  });
});

/** A random embed tree as the core could give it: notes, with cuts where the core makes them. */
const tree = fc.letrec<{ node: Embed }>((tie) => ({
  node: fc.oneof(
    { depthSize: "small", withCrossShrink: true },
    fc.constantFrom<Embed>({ kind: "cycle", path: "X.md" as NotePath, title: "X" }, { kind: "too_deep", path: "Y.md" as NotePath, title: "Y" }, { kind: "limit", path: "Z.md" as NotePath, title: "Z" }, { kind: "missing" }),
    fc.array(tie("node"), { maxLength: 3 }).map((children): Embed => {
      const text = children.map((_, i) => `![[N${String(i)}]]\n`).join("") || "Body\n";
      return noteEmbed("N.md", "N", text, { embeds: children.map((embed, i) => ({ line: i + 1, embed })) });
    }),
  ),
}));

const notes = (e: Embed): number => (e.kind === "note" ? 1 + e.embeds.reduce((n, inner) => n + notes(inner.embed), 0) : 0);
const chips = (e: Embed): number => (e.kind === "note" ? e.embeds.reduce((n, inner) => n + chips(inner.embed), 0) : e.kind === "missing" ? 0 : 1);
const missing = (e: Embed): number => (e.kind === "missing" ? 1 : e.kind === "note" ? e.embeds.reduce((n, inner) => n + missing(inner.embed), 0) : 0);
/** How deep frames nest: a note's frame holds its embeds' frames; a missing note is a frame too. */
const depth = (e: Embed): number => (e.kind === "note" ? 1 + Math.max(0, ...e.embeds.map((inner) => depth(inner.embed))) : e.kind === "missing" ? 1 : 0);

describe("R-3.6.106: over any embed tree", () => {
  it("draws one frame per note (and per missing note), nested as deep as the tree, every cut as a chip", () => {
    fc.assert(
      fc.property(tree.node, (embed) => {
        const { container, unmount } = show(<EmbedView from={HOST} spec={spec("N")} embed={embed} />);
        const frames = container.querySelectorAll(".note-embed");
        expect(frames).toHaveLength(notes(embed) + missing(embed));
        let deepest = 0;
        for (const frame of frames) {
          let d = 0;
          for (let at: Element | null = frame; at !== null; at = at.parentElement?.closest(".note-embed") ?? null) d += 1;
          deepest = Math.max(deepest, d);
        }
        expect(deepest).toBe(depth(embed));
        // Every cut is a chip (a link), never a frame.
        const cuts = container.querySelectorAll(".note-embed__chip");
        expect(cuts.length).toBe(chips(embed));
        unmount();
      }),
      { numRuns: 40 },
    );
  });
});

describe("R-3.6.168: text drawn outside any vault (a release's notes)", () => {
  it("reads a query block as its code, draws no stats, and shows embeds as links that ask nothing of a vault", async () => {
    const core = createFakeCore();
    const asked = vi.spyOn(core, "queryTasks");
    const embedded = vi.spyOn(core, "embed");
    const text = "## Notes\n\n```query\nstatus:open\n```\n\n```stats\ntasks\n```\n\n![[Plan]]\n\n![shot](shot.png)\n";
    const path = "release-notes/0.1.5.md" as NotePath;
    const e = env({ vault: null });
    show(<ReadOnlyNote path={path} text={text} parsed={coreParse(path, text)} linkStates={new Map()} />, core, e);
    expect(screen.getByText("Notes")).toHaveClass("cm-heading-2");
    expect(screen.getByText("status:open")).toBeInTheDocument();
    expect(screen.queryByText("tasks")).toBeNull();
    expect(screen.getByText("shot")).toHaveClass("print-link");
    fireEvent.click(screen.getByRole("link", { name: en["link.chip.note"].replace("{text}", "Plan") }));
    expect(e.openLink).toHaveBeenCalledWith(path, { kind: "embed", syntax: "wiki", target: "Plan" } satisfies LinkRef);
    expect(asked).not.toHaveBeenCalled();
    expect(embedded).not.toHaveBeenCalled();
    // The code block's highlighting settles.
    await act(() => Promise.resolve());
  });
});
