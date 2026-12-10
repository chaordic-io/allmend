// SPDX-License-Identifier: AGPL-3.0-or-later
// Link chips in the live view (R-3.6.96; docs/proposals/friendlier-linking.md §3.2): each link off
// the cursor shows as a chip with what it points at now (the core's `linkStates`, one batched call
// per parse when the targets or the vault's revision changed), never its syntax.
import { StateEffect, StateField, type Extension } from "@codemirror/state";
import { ViewPlugin, WidgetType, type EditorView, type ViewUpdate } from "@codemirror/view";
import type { LinkQuery, LinkRef, LinkState, ParsedNote, TaskStatus } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { parseField, setParse } from "./editorFormat";
import { holderNames, type ListFormat } from "../tasks/claims";
import { isFileTarget } from "../attachments/files";

/** A link spec's own facts, from the parse: what it is, its heading part and its text. */
export interface LinkSpecData {
  readonly link: LinkRef;
  readonly heading: string | null;
  /** The link's own text (`[[Note|text]]`, `[text](…)`), if it has one. */
  readonly text: string | null;
}

/** The key a link's state is kept under: what the core resolves, not where it is written. */
export function linkKey(link: { readonly kind: string; readonly syntax: string; readonly target: string; readonly heading?: string | null }): string {
  return JSON.stringify([link.kind, link.syntax, link.target, link.heading ?? null]);
}

/**
 * The links of a parse that show as chips, each once: a file's embed and an image keep their
 * drawing (R-3.6.36); a note's embed is a chip inside a sentence (R-3.6.106).
 */
export function chipLinks(parsed: ParsedNote): LinkQuery[] {
  const out = new Map<string, LinkQuery>();
  for (const l of parsed.links) {
    if ((l.kind === "embed" && isFileTarget(l.target)) || l.image === true) continue;
    const q: LinkQuery = { kind: l.kind, syntax: l.syntax, target: l.target, heading: l.heading ?? null };
    out.set(linkKey(q), q);
  }
  return [...out.values()];
}

/** The chips' states, by {@link linkKey}. */
export const setLinkStates = StateEffect.define<ReadonlyMap<string, LinkState>>();
/** Ask again even when the targets are the same (the vault's revision changed: a task completed elsewhere). */
export const refreshLinkStates = StateEffect.define();

export const linkStatesField = StateField.define<ReadonlyMap<string, LinkState>>({
  create: () => new Map(),
  update(value, tr) {
    for (const e of tr.effects) if (e.is(setLinkStates)) return e.value;
    return value;
  },
});

/**
 * Keeps the chips' states current: after a parse whose set of link targets differs from the last
 * one asked for, or on {@link refreshLinkStates}, one `linkStates` call for all of them. Typing
 * prose sends none (R-3.6.96). An answer that arrives after a newer question is dropped.
 */
export function linkStatesSync(request: (links: readonly LinkQuery[]) => Promise<readonly LinkState[]>, opening: ParsedNote | null): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      asked = "";
      readonly view: EditorView;
      constructor(view: EditorView) {
        this.view = view;
        this.ask(false);
      }
      update(u: ViewUpdate) {
        const parsed = u.transactions.some((tr) => tr.effects.some((e) => e.is(setParse)));
        const refresh = u.transactions.some((tr) => tr.effects.some((e) => e.is(refreshLinkStates)));
        if (parsed || refresh) this.ask(refresh);
      }
      ask(force: boolean) {
        // Before the editor's first parse, the note's as it was opened.
        const parsed = this.view.state.field(parseField, false)?.parsed ?? opening;
        if (parsed === null) return;
        const links = chipLinks(parsed);
        const key = links.map(linkKey).join("\n");
        if (!force && key === this.asked) return;
        this.asked = key;
        if (links.length === 0) {
          queueMicrotask(() => {
            this.view.dispatch({ effects: setLinkStates.of(new Map()) });
          });
          return;
        }
        request(links).then(
          (states) => {
            if (this.asked !== key) return;
            this.view.dispatch({ effects: setLinkStates.of(new Map(links.map((l, i) => [linkKey(l), states[i] ?? { kind: "missing" }] as const))) });
          },
          () => {
            // A chip without its state shows the link's text, as before: never an error in the text.
          },
        );
      }
    },
  );
  return [linkStatesField, plugin];
}

type T = (key: MessageKey, values?: Record<string, string | number>) => string;

/** What a chip shows and says (R-3.6.96). */
export interface ChipView {
  readonly kind: "note" | "task" | "web" | "file" | "missing";
  readonly text: string;
  /** A task chip's box: its state only, never a control. */
  readonly check: "open" | "done" | "cancelled" | null;
  /** A task's state in words: "Blocked", its status, "Taken by …" (as its row says it, R-3.6.70). */
  readonly marks: readonly string[];
  /** Its accessible name: the kind, the text and the state. */
  readonly label: string;
}

const fileName = (path: string) => path.split("/").at(-1) ?? path;

/**
 * A task's closed state in words ("done", "cancelled"), none when open: what a chip's name says
 * after its text, and so the picker's and the card's rows too (R-3.6.96).
 */
export function statusWords(status: TaskStatus, t: T): readonly string[] {
  return status === "done" ? [t("link.chip.done")] : status === "cancelled" ? [t("link.chip.cancelled")] : [];
}

/**
 * What the chip of `spec` shows, from its state (none yet: its own text or target). `list`: the
 * locale's list of names, for a task's holders, named as everywhere else (claims.ts `holderNames`).
 */
export function chipView(spec: LinkSpecData, state: LinkState | undefined, t: T, list: ListFormat): ChipView {
  const own = spec.text?.trim() === "" ? null : spec.text;
  const written = spec.heading === null ? spec.link.target : `${spec.link.target}#${spec.heading}`;
  if (spec.link.kind === "external") {
    const text = own ?? spec.link.target;
    return { kind: "web", text, check: null, marks: [], label: t("link.chip.web", { text }) };
  }
  if (state === undefined || state.kind === "missing") {
    const text = own ?? written;
    if (state === undefined) return { kind: "note", text, check: null, marks: [], label: t("link.chip.note", { text }) };
    return { kind: "missing", text, check: null, marks: [], label: t("link.chip.missing", { target: written }) };
  }
  switch (state.kind) {
    case "note": {
      const title = spec.heading === null ? state.title : `${state.title} › ${spec.heading}`;
      const text = own ?? title;
      // A section link whose heading isn't in the note (any more): a missing link, which still
      // opens the note (R-3.6.96).
      if (spec.heading !== null && state.heading_found === false) {
        return { kind: "missing", text, check: null, marks: [], label: t("link.chip.missingHeading", { heading: spec.heading, title: state.title }) };
      }
      return { kind: "note", text, check: null, marks: [], label: t("link.chip.note", { text }) };
    }
    case "task": {
      const text = own ?? state.title;
      const marks = [
        ...(state.blocked && state.status === "open" ? [t("link.chip.blocked")] : []),
        ...(state.status_name === null ? [] : [state.status_name]),
        ...(state.held_by.length === 0 ? [] : [t("task.heldBy", { names: holderNames(t, list, state.held_by, false) })]),
      ];
      const label = [t("link.chip.task", { text }), ...statusWords(state.status, t), ...marks].join(", ");
      return { kind: "task", text, check: state.status, marks, label };
    }
    case "file": {
      const text = own ?? fileName(state.path);
      return { kind: "file", text, check: null, marks: [], label: t("link.chip.file", { text }) };
    }
    case "web": {
      const text = own ?? state.address;
      return { kind: "web", text, check: null, marks: [], label: t("link.chip.web", { text }) };
    }
  }
}

/** A link's chip: its kind's icon, a task's box, its text (ellipsized, the whole in its name and title) and its state's marks. */
export class LinkChipWidget extends WidgetType {
  readonly view: ChipView;
  readonly attributes: Readonly<Record<string, string>>;
  constructor(view: ChipView, attributes: Readonly<Record<string, string>>) {
    super();
    this.view = view;
    this.attributes = attributes;
  }
  override eq(other: LinkChipWidget): boolean {
    return JSON.stringify(other.view) === JSON.stringify(this.view) && JSON.stringify(other.attributes) === JSON.stringify(this.attributes);
  }
  toDOM(): HTMLElement {
    const chip = document.createElement("span");
    // `cm-link` and its data attributes: Ctrl/Cmd+click opens it as any link (R-3.6.19).
    chip.className = `cm-link cm-link-chip cm-link-chip--${this.view.kind}`;
    for (const [name, value] of Object.entries(this.attributes)) chip.setAttribute(name, value);
    chip.setAttribute("role", "link");
    chip.setAttribute("aria-label", this.view.label);
    chip.title = this.view.text;
    const icon = document.createElement("span");
    icon.className = this.view.check === null ? "cm-link-chip__icon" : `cm-link-chip__check cm-link-chip__check--${this.view.check}`;
    icon.setAttribute("aria-hidden", "true");
    chip.append(icon);
    const text = document.createElement("span");
    text.className = "cm-link-chip__text";
    text.textContent = this.view.text;
    text.setAttribute("aria-hidden", "true");
    chip.append(text);
    for (const mark of this.view.marks) {
      const m = document.createElement("span");
      m.className = "cm-link-chip__mark";
      m.textContent = mark;
      m.setAttribute("aria-hidden", "true");
      chip.append(m);
    }
    return chip;
  }
  override ignoreEvent(): boolean {
    // A click places the cursor beside the chip, which unfolds it for editing (R-3.6.96).
    return false;
  }
}
