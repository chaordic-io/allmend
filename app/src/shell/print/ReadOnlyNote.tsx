// SPDX-License-Identifier: AGPL-3.0-or-later
// A note as it reads in the normal view, read-only (R-3.6.52, R-3.6.106): the one renderer print
// and note embeds share (docs/proposals/notes-round.md §3.3). Built from the core's parse through
// the live preview's specs (../editor/specs.ts), laid out line by line (./layout.ts): headings,
// lists, checkboxes that show their state, tokens as chips, links as their chips read, images
// and file embeds, diagrams, code, tables, formulas, `query` blocks as task lists, and note
// embeds as framed notes with a header and "Open" (on paper: no buttons). Nothing here reads
// markdown, and nothing here writes.
import { createContext, use, useEffect, useRef, useState, type MouseEvent, type ReactNode } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { Embed, LinkRef, LinkState, NoteEmbed, NotePath, ParsedNote, StatsBlock, TaskRow, VaultId, VaultScope } from "../../core/types";
import { StatsBlockView } from "../insights/StatsBlockView";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useList, useT } from "../../i18n/useT";
import { AttachmentEmbed, InPrint, type RemoteLoads } from "../attachments/Attachments";
import { fileNameOf } from "../attachments/files";
import { highlightRuns, type CodeRun } from "../editor/codeHighlight";
import { chipLabel } from "../editor/chips";
import { mountDiagram } from "../editor/diagram";
import { mountMath } from "../editor/math";
import { buildSpecs } from "../editor/specs";
import { chipView, linkKey, type ChipView } from "../editor/linkChips";
import { ERROR_MESSAGES } from "../errors";
import { GLYPHS } from "../format";
import { queryErrorMessage } from "../queryErrors";
import { printLayout, reflow as reflowed, type PrintBlock, type PrintPart } from "./layout";
import { Checkbox, TaskListPrint } from "./TaskListPrint";
import { ChipParts } from "../tasks/TitleText";

/** Where a read-only note is drawn: on paper, or in the editor as an embed. */
export interface ReadOnlyEnv {
  /**
   * The vault the note is in; `null` for text drawn outside any vault, such as a release's notes
   * in the update offer (R-3.6.168): a `query` block then reads as its code, a `stats` block
   * draws nothing (it has no vault to count), and embeds read as their links.
   */
  readonly vault: VaultId | null;
  /** On paper (R-3.6.52): static, no buttons; images draw at once (`InPrint`); diagrams light. */
  readonly print: boolean;
  /** The remote images the user loaded in the open note (R-3.6.36). */
  readonly remote?: RemoteLoads;
  /** The vault's revision: an embed is asked for again when it moves on (R-3.6.106). */
  readonly revision: number;
  readonly onOpenPdf: (path: NotePath) => void;
  /** Opens a note at a line: an embed's "Open", a double-click on it (R-3.6.106). */
  readonly openNote: (path: NotePath, line: number | undefined) => void;
  /** Opens a link written in the note at `from`, as a click on a link does (R-3.6.13). */
  readonly openLink: (from: NotePath, link: LinkRef) => void;
}

const Env = createContext<ReadOnlyEnv | null>(null);
export const ReadOnlyEnvProvider = Env.Provider;

/** The note whose text is drawn: where its links resolve from, their states, and its embeds' answers. */
interface Here {
  readonly path: NotePath;
  readonly states: ReadonlyMap<string, LinkState>;
  /** By line: what each note embed in it draws, from its embedding note's answer; `null` for the note on its own, whose embeds are asked for. */
  readonly embeds: ReadonlyMap<number, Embed> | null;
}

const HereContext = createContext<Here | null>(null);

function useEnv(): ReadOnlyEnv {
  const env = use(Env);
  if (env === null) throw new Error("ReadOnlyNote needs a ReadOnlyEnvProvider");
  return env;
}

/** The vault of a part that is drawn only inside one (the branches in {@link Block} and {@link Part} keep the rest out). */
function useVault(): VaultId {
  const { vault } = useEnv();
  if (vault === null) throw new Error("a vault's part drawn outside a vault");
  return vault;
}

function useHere(): Here {
  const here = use(HereContext);
  if (here === null) throw new Error("a read-only note's part outside its note");
  return here;
}

function Diagram({ code }: { readonly code: string }) {
  const t = useT();
  const { print } = useEnv();
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (box.current === null) return;
    return mountDiagram(box.current, code, { image: t("diagram.image"), failed: t("diagram.failed"), elkUnavailable: t("diagram.elkUnavailable") }, print ? "light" : undefined);
  }, [code, t, print]);
  return <div ref={box} className="cm-diagram" />;
}

/** A formula (R-3.6.102), drawn as on screen: MathML prints natively; its loading is waited for. */
function MathPrint({ tex, source, display, block }: { readonly tex: string; readonly source: string; readonly display: boolean; readonly block: boolean }) {
  const t = useT();
  const box = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (box.current === null) return;
    return mountMath(box.current, tex, source, display, { failed: (reason) => t("math.failed", { reason }) });
  }, [tex, source, display, t]);
  // A span either way: a block one is laid out as a block (styles.css).
  return <span ref={box} className={block ? "cm-math cm-math--block" : "cm-math"} />;
}

function Code({ code, language }: { readonly code: string; readonly language: string | null }) {
  const [runs, setRuns] = useState<readonly CodeRun[] | null | "loading">("loading");
  useEffect(() => {
    let alive = true;
    void highlightRuns(code, language).then((next) => {
      if (alive) setRuns(next);
    });
    return () => {
      alive = false;
    };
  }, [code, language]);
  return (
    <div className={`cm-codeblock${runs === "loading" && language !== null ? " print-code--loading" : ""}`}>
      <pre className="cm-codeblock__pre">
        <code>
          {runs === null || runs === "loading"
            ? code
            : runs.map((run, i) =>
                run.cls === "" ? (
                  run.text
                ) : (
                  <span key={i} className={run.cls}>
                    {run.text}
                  </span>
                ),
              )}
        </code>
      </pre>
    </div>
  );
}

/**
 * A `query` block's tasks, as its list shows them by default (its own status); a query that
 * fails, or can't be run, prints why, as the editor's widget shows it.
 */
function QueryTasks({ query }: { readonly query: string }) {
  const core = useCore();
  const t = useT();
  const vault = useVault();
  const [shown, setShown] = useState<{ readonly rows: readonly TaskRow[] } | { readonly failed: string } | null>(null);
  useEffect(() => {
    let alive = true;
    const scope: VaultScope = { kind: "vault", vault };
    core.queryTasks(scope, { kind: "query", text: query }).then(
      (result) => {
        if (!alive) return;
        if (result.ok) setShown({ rows: result.tasks ?? [] });
        else setShown({ failed: t("query.failed", { reason: t(result.error === undefined ? "query.invalid" : queryErrorMessage(result.error)) }) });
      },
      (raw: unknown) => {
        if (alive) setShown({ failed: t(ERROR_MESSAGES[toCoreError(raw).code]) });
      },
    );
    return () => {
      alive = false;
    };
  }, [core, query, vault, t]);
  if (shown === null) return <div className="print-query--loading" />;
  if ("failed" in shown) return <p className="print-list__failed">{shown.failed}</p>;
  return <TaskListPrint rows={shown.rows} />;
}

/** A `stats` block's numbers (R-3.6.131), as the editor draws them. */
function StatsInNote({ block }: { readonly block: StatsBlock }) {
  const vault = useVault();
  const { revision } = useEnv();
  return <StatsBlockView vault={vault} block={block} revision={revision} />;
}

function Block({ block }: { readonly block: PrintBlock }) {
  const { vault } = useEnv();
  switch (block.kind) {
    case "diagram":
      return <Diagram code={block.code} />;
    case "code":
      return <Code code={block.code} language={block.language} />;
    case "query":
      return vault === null ? <Code code={block.query} language={null} /> : <QueryTasks query={block.query} />;
    case "stats":
      return vault === null ? null : <StatsInNote block={block.block} />;
    case "math":
      return <MathPrint tex={block.tex} source={block.source} display block />;
    case "table":
      return <TablePrint block={block} />;
    case "noteEmbed":
      return <EmbedLine block={block} />;
  }
}

/** A table as a grid (R-3.6.65); its header row repeats atop each printed page it runs onto. */
function TablePrint({ block }: { readonly block: Extract<PrintBlock, { kind: "table" }> }) {
  const [head, ...body] = block.rows;
  const cell = (parts: readonly PrintPart[], c: number, header: boolean) => {
    const align = block.alignments[c] ?? "none";
    const content = parts.map((part, j) => <Part key={j} part={part} />);
    const style = align === "none" ? undefined : { textAlign: align };
    return header ? (
      <th key={c} scope="col" style={style}>
        {content}
      </th>
    ) : (
      <td key={c} style={style}>
        {content}
      </td>
    );
  };
  return (
    <table className="cm-table__grid print-table">
      {head !== undefined && (
        <thead>
          <tr>{head.map((parts, c) => cell(parts, c, true))}</tr>
        </thead>
      )}
      {body.length > 0 && (
        <tbody>
          {body.map((row, r) => (
            <tr key={r}>{row.map((parts, c) => cell(parts, c, false))}</tr>
          ))}
        </tbody>
      )}
    </table>
  );
}

/** A link as its chip reads (R-3.6.96): on paper its text, in an embed a link that opens it. */
function LinkPart({ part }: { readonly part: Extract<PrintPart, { kind: "link" }> }) {
  const t = useT();
  const list = useList();
  const env = useEnv();
  const here = useHere();
  const view = chipView(part, here.states.get(linkKey({ ...part.link, heading: part.heading })), t, list);
  if (!env.print) return <ChipLink view={view} onOpen={() => { env.openLink(here.path, part.link); }} />;
  // On paper (R-3.6.52): a task with its box, a web link with its address.
  if (view.kind === "task")
    return (
      <span className="print-link">
        {/* A closed task, done or cancelled, prints checked, as its row does (TaskRows). */}
        <Checkbox checked={view.check !== "open"} />
        {view.text}
      </span>
    );
  if (view.kind === "web" && view.text !== part.link.target)
    return (
      <span className="print-link">
        {view.text}
        <span className="print-link-target">{[" (", part.link.target, ")"].join("")}</span>
      </span>
    );
  return <span className="print-link">{view.text}</span>;
}

/**
 * A chip that opens what it points at on a click (inside an embed nothing is edited, so a click
 * needs no modifier, R-3.6.106). Not a `cm-link-chip`: the editor's preview card reads those as
 * links of the open note, and this one is written in another.
 */
function ChipLink({ view, onOpen }: { readonly view: ChipView; readonly onOpen: () => void }) {
  return (
    <button type="button" role="link" className={`note-embed__link note-embed__link--${view.kind}`} aria-label={view.label} title={view.text} onClick={onOpen}>
      <ChipParts view={view} />
    </button>
  );
}

function Part({ part }: { readonly part: PrintPart }) {
  const t = useT();
  const intl = useIntl();
  const { preference } = useDateFormat();
  const env = useEnv();
  const here = useHere();
  switch (part.kind) {
    case "text":
      return part.classes.length === 0 ? <>{part.text}</> : <span className={part.classes.join(" ")}>{part.text}</span>;
    case "target":
      // The target in brackets after the link's text, as print shows a link's address; on
      // screen the link's chip says where it goes.
      return env.print ? <span className="print-link-target">{[" (", part.target, ")"].join("")}</span> : null;
    case "math":
      return <MathPrint tex={part.tex} source={part.source} display={part.display} block={false} />;
    case "checkbox":
      return <Checkbox checked={part.checked} />;
    case "chip":
      return <span className="cm-chip">{chipLabel(part.token, intl, t, preference)}</span>;
    case "bullet":
      return <span className="cm-bullet" aria-hidden="true" />;
    case "embed":
      if (env.vault === null) return <span className="print-link">{part.alt === "" ? fileNameOf(part.link.target) : part.alt}</span>;
      return <AttachmentEmbed vault={env.vault} from={here.path} link={part.link} alt={part.alt} onOpenPdf={env.onOpenPdf} revision={env.revision} {...(env.remote === undefined ? {} : { remote: env.remote })} />;
    case "link":
      return <LinkPart part={part} />;
  }
}

/**
 * A note's text drawn read-only (R-3.6.52, R-3.6.106) as the note at `path`: `linkStates` are its
 * chips' states by {@link linkKey}; `embeds`, what each note embed in it draws by line (an
 * embedded note's answer has them), or none for the note on its own, whose embeds are asked for.
 */
export function ReadOnlyNote({
  path,
  text,
  parsed,
  linkStates,
  embeds = null,
  reflow = false,
}: {
  readonly path: NotePath;
  readonly text: string;
  readonly parsed: ParsedNote;
  readonly linkStates: ReadonlyMap<string, LinkState>;
  readonly embeds?: ReadonlyMap<number, Embed> | null;
  /** Read rather than edited (the release notes, R-3.6.168): a paragraph's lines flow as one ({@link reflowed}). */
  readonly reflow?: boolean;
}) {
  const { print } = useEnv();
  const laid = printLayout(text, buildSpecs(parsed, text));
  const items = reflow ? reflowed(laid) : laid;
  return (
    <HereContext value={{ path, states: linkStates, embeds }}>
      <InPrint.Provider value={print}>
        <div className={print ? "print-note cm-content" : "print-note note-embed__note"}>
          {items.map((item, i) =>
            item.kind === "block" ? (
              <Block key={i} block={item.block} />
            ) : (
              <div key={i} className={["cm-line", ...item.classes].join(" ")}>
                {item.parts.length === 0 ? <br /> : item.parts.map((part, j) => <Part key={j} part={part} />)}
              </div>
            ),
          )}
        </div>
      </InPrint.Provider>
    </HereContext>
  );
}

/** A note embed's line in a read-only note: drawn from its embedding note's answer, or asked for. */
function EmbedLine({ block }: { readonly block: Extract<PrintBlock, { kind: "noteEmbed" }> }) {
  const here = useHere();
  const { vault } = useEnv();
  const spec = { link: block.link, heading: block.heading, text: block.text };
  if (vault === null) return <EmbedChip from={here.path} spec={spec} embed={null} />;
  if (here.embeds === null) return <FetchedEmbed from={here.path} spec={spec} />;
  const embed = here.embeds.get(block.line);
  // One the core didn't draw (past its line limit) reads as its link.
  if (embed === undefined) return <EmbedChip from={here.path} spec={spec} embed={null} />;
  return <EmbedView from={here.path} spec={spec} embed={embed} />;
}

/** A note embed as written: its link, its heading part and its own text. */
export interface EmbedSpec {
  readonly link: LinkRef;
  readonly heading: string | null;
  readonly text: string | null;
}

/** The links' states of an embedded note, by {@link linkKey}, from the core's answer. */
function statesOf(embed: NoteEmbed): ReadonlyMap<string, LinkState> {
  return new Map(embed.parsed.links.map((l, i) => [linkKey({ kind: l.kind, syntax: l.syntax, target: l.target, heading: l.heading ?? null }), embed.link_states[i] ?? { kind: "missing" }] as const));
}

/**
 * A note embed written in the note at `from`, asked of the core (R-3.10.40): again when the
 * vault's revision moves on, so it follows its note (R-3.6.106). Loading, it is marked so print
 * waits for it (R-3.6.52).
 */
export function FetchedEmbed({ from, spec }: { readonly from: NotePath; readonly spec: EmbedSpec }) {
  const core = useCore();
  const t = useT();
  const env = useEnv();
  const vault = useVault();
  const { revision } = env;
  const { kind, syntax, target } = spec.link;
  const heading = spec.heading;
  const [shown, setShown] = useState<{ readonly embed: Embed } | { readonly failed: string } | null>(null);
  useEffect(() => {
    let alive = true;
    core.embed(vault, from, { kind, syntax, target, heading }).then(
      (embed) => {
        if (alive) setShown({ embed });
      },
      (raw: unknown) => {
        if (alive) setShown({ failed: t(ERROR_MESSAGES[toCoreError(raw).code]) });
      },
    );
    return () => {
      alive = false;
    };
    // `revision`: asked again when the vault moves on.
  }, [core, vault, from, kind, syntax, target, heading, revision, t]);
  // The last answer stays while a newer one comes, so a revision doesn't blink the embed.
  if (shown === null) return <div className="note-embed note-embed--loading" />;
  if ("failed" in shown) return <p className="note-embed__failed">{t("embed.failed", { target: written(spec), reason: shown.failed })}</p>;
  // Written in the note on screen: its header shows the link's preview card on hover (R-3.6.97).
  return <EmbedView from={from} spec={spec} embed={shown.embed} card={!env.print} />;
}

/** The embed's target as written, with its heading part. */
function written(spec: EmbedSpec): string {
  return spec.heading === null ? spec.link.target : `${spec.link.target}#${spec.heading}`;
}

/** What an embed written in the note at `from` draws, from the core's answer (R-3.6.106). */
export function EmbedView({ from, spec, embed, card = false }: { readonly from: NotePath; readonly spec: EmbedSpec; readonly embed: Embed; readonly card?: boolean }) {
  const env = useEnv();
  const vault = useVault();
  const t = useT();
  switch (embed.kind) {
    case "note":
      return <NoteEmbedFrame embed={embed} card={card ? spec.link : null} />;
    case "missing":
      return (
        <EmbedFrame name={written(spec)} open={null} card={card ? spec.link : null} missing>
          <p className="note-embed__missing">{t("embed.missing", { target: written(spec) })}</p>
        </EmbedFrame>
      );
    case "missing_heading":
      return (
        <EmbedFrame name={`${embed.title} › ${embed.heading}`} open={{ path: embed.path, line: undefined }} card={card ? spec.link : null} missing>
          <p className="note-embed__missing">{t("embed.missingHeading", { heading: embed.heading, title: embed.title })}</p>
        </EmbedFrame>
      );
    case "file":
      return <AttachmentEmbed vault={vault} from={from} link={spec.link} alt={spec.text ?? fileNameOf(spec.link.target)} onOpenPdf={env.onOpenPdf} revision={env.revision} {...(env.remote === undefined ? {} : { remote: env.remote })} />;
    case "cycle":
    case "too_deep":
    case "limit":
      return <EmbedChip from={from} spec={spec} embed={embed} />;
  }
}

/**
 * An embed drawn as its link (R-3.6.106): a cycle says "Embedded above", one too deep "Too deeply
 * embedded"; one past the notes an embed draws, or one not drawn, is its plain chip.
 */
function EmbedChip({ from, spec, embed }: { readonly from: NotePath; readonly spec: EmbedSpec; readonly embed: Extract<Embed, { kind: "cycle" | "too_deep" | "limit" }> | null }) {
  const t = useT();
  const list = useList();
  const env = useEnv();
  // The embedding note's chips' states, when it is itself drawn read-only.
  const here = use(HereContext);
  const state: LinkState | undefined = embed === null ? here?.states.get(linkKey({ ...spec.link, heading: spec.heading })) : { kind: "note", path: embed.path, title: embed.title, heading_found: null };
  const base = chipView({ link: spec.link, heading: spec.heading, text: spec.text }, state, t, list);
  const reason = embed?.kind === "cycle" ? t("embed.above") : embed?.kind === "too_deep" ? t("embed.tooDeep") : null;
  const view: ChipView = reason === null ? base : { ...base, marks: [reason], label: `${base.label}, ${reason}` };
  return (
    <div className="cm-line note-embed__chip">
      {env.print ? (
        <span className="print-link">{[view.text, ...view.marks].join(GLYPHS.separator)}</span>
      ) : (
        <ChipLink
          view={view}
          onOpen={() => {
            env.openLink(from, spec.link);
          }}
        />
      )}
    </div>
  );
}

/** The frame of an embed: its header (the note's icon, its name, "Open"), then its content. */
function EmbedFrame({
  name,
  open,
  card = null,
  missing = false,
  children,
}: {
  readonly name: string;
  /**
   * The embed's link, when it is written in the note on screen: its header is then a chip of it
   * to the editor, whose hover shows the link's preview card (R-3.6.97).
   */
  readonly card?: LinkRef | null;
  /** What "Open" and a double-click open; none for a note that isn't there. */
  readonly open: { readonly path: NotePath; readonly line: number | undefined } | null;
  readonly missing?: boolean;
  readonly children: ReactNode;
}) {
  const t = useT();
  const env = useEnv();
  const go =
    open === null
      ? null
      : () => {
          env.openNote(open.path, open.line);
        };
  // A double-click opens the note, but not on what has a click of its own (R-3.6.106).
  const onDoubleClick = (event: MouseEvent) => {
    if (go === null || (event.target instanceof Element && event.target.closest("button, a, input, select") !== null)) return;
    go();
  };
  return (
    <div className={`note-embed${missing ? " note-embed--missing" : ""}`} role="group" aria-label={t("embed.label", { title: name })} onDoubleClick={onDoubleClick}>
      <div className="note-embed__header">
        <span className="note-embed__icon" aria-hidden="true" />
        <span
          className={card === null ? "note-embed__title" : "note-embed__title cm-link-chip"}
          title={name}
          {...(card === null ? {} : { "data-target": card.target, "data-kind": card.kind, "data-syntax": card.syntax })}
        >
          {name}
        </span>
        {!env.print && go !== null && (
          <button type="button" className="note-embed__open" onClick={go}>
            {t("embed.open")}
          </button>
        )}
      </div>
      {children}
    </div>
  );
}

/** An embedded note or section, framed (R-3.6.106): its text read-only, the embeds in it drawn in turn. */
function NoteEmbedFrame({ embed, card }: { readonly embed: NoteEmbed; readonly card: LinkRef | null }) {
  const t = useT();
  const env = useEnv();
  const name = embed.heading === null ? embed.title : `${embed.title} › ${embed.heading}`;
  const open = { path: embed.path, line: embed.line ?? undefined };
  return (
    <EmbedFrame name={name} open={open} card={card}>
      <div className="note-embed__body">
        <ReadOnlyNote path={embed.path} text={embed.text} parsed={embed.parsed} linkStates={statesOf(embed)} embeds={new Map(embed.embeds.map((e) => [e.line, e.embed] as const))} />
      </div>
      {embed.truncated &&
        (env.print ? (
          <p className="note-embed__more">{GLYPHS.more}</p>
        ) : (
          <button
            type="button"
            className="note-embed__more"
            onClick={() => {
              env.openNote(open.path, embed.start_line + embed.text.split("\n").length - 1);
            }}
          >
            {t("embed.more")}
          </button>
        ))}
    </EmbedFrame>
  );
}
