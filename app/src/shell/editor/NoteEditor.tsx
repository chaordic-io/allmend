// SPDX-License-Identifier: AGPL-3.0-or-later
// The note editor (06 "Notes"): CodeMirror 6 with live preview from the core's spans, clickable
// checkboxes, `[[` autocomplete, a raw-source toggle, the backlinks panel, conflict cards, and
// external edits merged in without losing the cursor. Loaded lazily (review-context: performance).
import { EditedBy } from "../agents/EditedBy";
import { HistoryPanel } from "../history/HistoryPanel";
import { autocompletion, startCompletion, type CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { Compartment, EditorSelection, EditorState } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { useCallback, useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { IntlProvider, useIntl } from "react-intl";
import type { CoreApi } from "../../core/api";
import { CoreProvider, useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { ApplyResult, Heading, LinkRef, NoteDocument, NotePath, Op, PlainDate, StatsBlock, Task, TaskId, TaskRef, VaultId, VaultSummary } from "../../core/types";
import type { PlatformApi } from "../../platform/api";
import { PlatformProvider, usePlatform } from "../../platform/PlatformProvider";
import { addFiles, linkInsertion, onAttachRequest, prepareFiles, refusalText } from "../attachments/attach";
import { OffsetMap } from "../../core/spans";
import { AttachmentEmbed, PdfViewer, type RemoteLoads } from "../attachments/Attachments";
import { useOpenLinkIn, useOpenNote, useOpenResolvedLink } from "../openLink";
import { usePressOutside } from "../usePressOutside";
import { formatSize, isFileTarget, kindOf, MAX_ATTACHMENT_BYTES, namesOnlyText, pastedStamp } from "../attachments/files";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { AppStateProvider, useAppState, useInVault, type AppState, useScopedRevision } from "../AppState";
import { ConflictCard } from "../ConflictCard";
import { useConflicts } from "../SharedConflicts";
import { SyncConflictCard, syncConflictKey } from "../SyncConflictCard";
import { EmptyState } from "../EmptyState";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { ERROR_MESSAGES } from "../errors";
import { ToastBridge, useToast, type ToastMessage } from "../Toast";
import { useLoad } from "../useLoad";
import { TaskQueryView } from "../views/TaskSection";
import { chipLabel } from "./chips";
import { formatKeymap, freshModel, freshParse, requestParse, runFormat, runMakeIntoTasks, setParse, whenParsed, type FormatAction, type Parser } from "./editorFormat";
import { insertDiagram, insertMath, insertTemplate, runProcedureItem, slashBlocked, slashMatches, slashStarts, type SlashId } from "./slashMenu";
import { ProcedureInputField } from "./ProcedureInputField";
import { TemplatePicker } from "../notes/templates";
import { DueDialog } from "../tasks/TaskDialogs";
import { linkInsertSpec, linkRequest, type LinkRequest } from "./linkPick";
import { LinkPicker } from "../links/LinkPicker";
import { useHoverCard } from "../links/useHoverCard";
import { FormatToolbar } from "./FormatToolbar";
import { findInNote, findLabels, openFindFromPage } from "./findPanel";
import { formatState, PLAIN, tasksToMake, type FormatState } from "./formatting";
import { tasksTip } from "./tasksTip";
import { MakeTasksTip, tipShortcutWords } from "./MakeTasksTip";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { mountDiagram } from "./diagram";
import { mountMath } from "./math";
import { linkAt, linkOf, livePreview, setRaw, setSpecs, type NoteEmbedSpec } from "./livePreview";
import { chipView, linkKey, linkStatesField, linkStatesSync, refreshLinkStates, setLinkStates } from "./linkChips";
import { linkCard, type CardAnchor } from "./linkCard";
import { LinkCard } from "../links/LinkCard";
import { LINK_DRAG, linkSourceOf, linkTextFor, useCopyLink, vaultOf } from "../links/copyLink";
import { minimalChange } from "./merge";
import { editorShadow } from "./shadow";
import { changeOf, useCompletionToast } from "../tasks/useTaskActions";
import { CreateProjectDialog, type ProjectAnswer } from "../notes/ProjectFolder";
import { unknownProjectToken } from "./projectToken";
import { buildSpecs, taskId } from "./specs";
import { acquireNote, asEditorText, fromCore, fromTwin, type Member, type SharedNote } from "./sharedNote";
import { LiveSession, type LiveState } from "./liveSession";
import { LiveHere } from "./LiveHere";
import { PaneProvider, usePane, type PaneInfo } from "../layout/pane";
import { NoteSideHandle } from "../layout/PanelHandles";
import { DateFormatBridge, useDateFormat, type DateFormatState } from "../../i18n/I18nProvider";
import { GLYPHS } from "../format";
import { useRegisterPrintable, type Printable } from "../print/printing";
import { NotePrint } from "../print/PrintViews";
import { FetchedEmbed, ReadOnlyEnvProvider, type ReadOnlyEnv } from "../print/ReadOnlyNote";
import { LocalGraph } from "../insights/LocalGraph";
import { StatsBlockView } from "../insights/StatsBlockView";
import { usePrintItems } from "../print/usePrint";
import { RowMenu } from "../tasks/RowMenu";
import { insertFor } from "../links/insertFor";
import { linkContext } from "../linkContext";
import { OutcomeBridge, useAskOutcome, useCompleteOp } from "../tasks/Outcome";
import { Outline } from "./Outline";
import { useBookmarkItem } from "../notes/bookmarks";
import { useProcedureItems } from "../notes/procedures";
import { ProcedureHelp, useProcedureCheck } from "./ProcedureHelp";
import { currentHeading, onGoToHeadingRequest, sameOutline, viewTopHeight } from "./outlineTree";
import { publishContextCommands } from "../contextCommands";
import type { Command } from "../commands";
import type { MenuItem } from "../Menu";
import { AnchoredMenu, anchorOf, type Anchor } from "../ui/AnchoredPopover";
import { copyText } from "../ui/copy";
import { focusEditor, insertTable, pasteAsTable, type TableHooks } from "./tableGrid";
import { TableSizePicker } from "./TableSizePicker";

/** Added to every other announcement, so the same words twice in a row are said twice. */
const REPEAT = "\u00a0";

/**
 * How long the note rests (no change to its text) before a line left with an unknown
 * `@project(key)` is asked about (§Q6; review app-ui-editor#2): pressing Enter and typing on is
 * not interrupted, nor does a keystroke meant for the note answer the question.
 */
export const PROJECT_ASK_REST_MS = 500;

/** What a change to a line's task does: its op, and what follows the result (see `taskOpRef`). */
type TaskChange = (ref: TaskRef, task: Task) => Promise<{ readonly op: Op; readonly after?: (result: ApplyResult) => void } | null>;

function sameFormat(a: FormatState, b: FormatState): boolean {
  return (Object.keys(a) as (keyof FormatState)[]).every((key) => a[key] === b[key]);
}

export { asEditorText, SAVE_DELAY_MS } from "./sharedNote";

/**
 * The link to a place the cursor rests in or beside, for the one field's link commands
 * (R-3.6.97): no web link, no link the core resolves to nothing, and no file that opens in the
 * system's app, as the link's card offers them. A file's embed or an image has no chip state; its
 * target's extension says what it is.
 */
function placeLinkAt(state: EditorState): LinkRef | null {
  const sel = state.selection.main;
  const spec = sel.empty ? linkAt(state, sel.head) : null;
  if (spec === null || spec.link.kind === "external") return null;
  const known = state.field(linkStatesField, false)?.get(linkKey(spec.link));
  if (known?.kind === "missing" || (known?.kind === "file" && known.file_kind === "other")) return null;
  if (known === undefined && isFileTarget(spec.link.target) && kindOf(spec.link.target.split("#")[0] ?? "") === "other") return null;
  return spec.link;
}

/** A popover's anchor at the text's position `pos` (the "/" of the menu), else at the text's top. */
function anchorAtPos(editor: EditorView, pos: number): Anchor {
  const coords = editor.coordsAtPos(pos);
  const box = editor.contentDOM.getBoundingClientRect();
  return coords === null ? { left: box.left, top: box.top, bottom: box.top } : { left: coords.left, top: coords.top, bottom: coords.bottom };
}

/** The 1-based line at the top of the editor's visible part (R-3.6.101): where the outline's current heading is read. */
function topLine(editor: EditorView): number {
  const visible = Math.max(editor.scrollDOM.getBoundingClientRect().top, 0);
  const block = editor.lineBlockAtHeight(viewTopHeight(visible, editor.documentTop));
  return editor.state.doc.lineAt(Math.min(block.from, editor.state.doc.length)).number;
}


interface QueryWidgetRoot {
  readonly root: Root;
  readonly query: string;
}

interface WidgetContext {
  readonly core: CoreApi;
  readonly platform: PlatformApi;
  readonly state: AppState;
  readonly intl: ReturnType<typeof useIntl>;
  /** The date format setting (R-3.6.7), so a widget's dates follow it. */
  readonly dates: DateFormatState;
  readonly toast: (message: ToastMessage) => void;
  /** The app's Outcome dialog (R-3.6.71), for a task completed in a query block's list. */
  readonly askOutcome: ReturnType<typeof useAskOutcome>;
  /** The note's tab (R-3.6.109): a widget in a kept, hidden note loads nothing until it is shown (R-3.6.154). */
  readonly pane: PaneInfo;
}

interface StatsWidgetRoot {
  readonly root: Root;
  readonly block: StatsBlock;
}

/** A `stats` block's numbers (R-3.6.131): its own React root, as a query widget is, drawn again on a new revision. */
function renderStatsWidget(widget: StatsWidgetRoot, context: WidgetContext, note: { vault: VaultId }) {
  renderInWidget(widget.root, context, <StatsBlockView vault={note.vault} block={widget.block} revision={context.state.revision} />);
}

interface EmbedWidgetRoot {
  readonly root: Root;
  readonly link: LinkRef;
  readonly alt: string;
}

/** The note a widget is drawn in: its vault and path, its PDF viewer and its loaded remote images. */
interface WidgetNote {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly onOpenPdf: (path: NotePath) => void;
  readonly remote: RemoteLoads;
}

/**
 * Mounts a widget drawn by its own React root: `make` builds it around a new root in
 * `container`, it is kept in `map` under `id` (so the app's changes draw it again) and drawn
 * with `render`. The returned cleanup, for CodeMirror's destroy, forgets it and unmounts the
 * root after CodeMirror's own update (unmounting an embed also revokes its image's blob: URL).
 */
function mountWidget<W extends { readonly root: Root }>(map: Map<number, W>, id: number, container: HTMLElement, make: (root: Root) => W, render: (widget: W) => void): () => void {
  const widget = make(createRoot(container));
  map.set(id, widget);
  render(widget);
  return () => {
    map.delete(id);
    queueMicrotask(() => {
      widget.root.unmount();
    });
  };
}

/** Draws `content` into a widget's own React root with the app's contexts it needs (the language, the core, the platform, toasts). */
function renderInWidget(root: Root, context: WidgetContext, content: ReactNode) {
  root.render(
    <DateFormatBridge state={context.dates}>
      <IntlProvider locale={context.intl.locale} defaultLocale="en-US" messages={context.intl.messages}>
        <CoreProvider core={context.core}>
          <PlatformProvider platform={context.platform}>
            <PaneProvider value={context.pane}>
              <ToastBridge show={context.toast}>{content}</ToastBridge>
            </PaneProvider>
          </PlatformProvider>
        </CoreProvider>
      </IntlProvider>
    </DateFormatBridge>,
  );
}

/** An embedded file (R-3.6.36): its own React root, as a query widget is, with the app's contexts. */
function renderEmbedWidget(widget: EmbedWidgetRoot, context: WidgetContext, note: WidgetNote) {
  renderInWidget(widget.root, context, <AttachmentEmbed vault={note.vault} from={note.path} link={widget.link} alt={widget.alt} onOpenPdf={note.onOpenPdf} revision={context.state.revision} remote={note.remote} />);
}

interface NoteEmbedWidgetRoot {
  readonly root: Root;
  readonly spec: NoteEmbedSpec;
}

/** What an embedded note opens: a note at a line, and a link written in another note. */
interface EmbedOpeners {
  readonly openNote: (path: NotePath, line: number | undefined) => void;
  readonly openLink: (from: NotePath, link: LinkRef) => void;
}

/**
 * An embedded note (R-3.6.106): its own React root, as a query widget is, with the app's contexts
 * and the read-only renderer's place; drawn again on a new revision, so it follows its note.
 */
function renderNoteEmbedWidget(widget: NoteEmbedWidgetRoot, context: WidgetContext, note: WidgetNote, open: EmbedOpeners) {
  const env: ReadOnlyEnv = { vault: note.vault, print: false, remote: note.remote, revision: context.state.revision, onOpenPdf: note.onOpenPdf, openNote: open.openNote, openLink: open.openLink };
  renderInWidget(
    widget.root,
    context,
    <ReadOnlyEnvProvider value={env}>
      <FetchedEmbed from={note.path} spec={widget.spec} />
    </ReadOnlyEnvProvider>,
  );
}

/**
 * A `query` block's live task list. It is its own React root inside the editor's shadow root
 * (React delivers no events to portals there), with the app's contexts handed over.
 */
function renderQueryWidget(widget: QueryWidgetRoot, context: WidgetContext, labels: { label: string }, note: { vault: VaultId; path: NotePath }) {
  // Each block is its own list (R-3.6.45): its note and vault are in the key, as a project's and
  // a view's are, so the same query in another note keeps its own choice.
  const listKey = `block:${note.vault}:${note.path}:${widget.query}`;
  widget.root.render(
    <IntlProvider locale={context.intl.locale} defaultLocale="en-US" messages={context.intl.messages}>
      <CoreProvider core={context.core}>
        {/* The platform opens a link in a task's title (R-3.6.13). */}
        <PlatformProvider platform={context.platform}>
          <AppStateProvider value={context.state}>
            <PaneProvider value={context.pane}>
              <ToastBridge show={context.toast}>
                <OutcomeBridge ask={context.askOutcome}>
                  <TaskQueryView query={{ kind: "query", text: widget.query }} label={labels.label} emptyTitle="editor.queryEmpty" emptyBody="editor.queryEmptyBody" listKey={listKey} />
                </OutcomeBridge>
              </ToastBridge>
            </PaneProvider>
          </AppStateProvider>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>,
  );
}

/** A position in the editor's text, kept in place through changes (`mapPos`). */
interface Tracked {
  pos: number;
}

/** How many `[[` suggestions the menu offers at most (R-3.6.21): the best ranked. */
export const LINK_SUGGESTIONS = 50;

export function NoteEditor({ vault, path, line }: { readonly vault: VaultSummary; readonly path: NotePath; readonly line?: number }) {
  const t = useT();
  const intl = useIntl();
  const dates = useDateFormat();
  const dateFormat = dates.preference;
  const core = useCore();
  const reportError = useReportError();
  const platform = usePlatform();
  const appState = useAppState();
  const inVault = useInVault();
  const { bump } = appState;
  const toast = useToast();
  const completed = useCompletionToast();
  const completeOp = useCompleteOp();
  const askOutcome = useAskOutcome();
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  /**
   * The note's one document (R-3.6.109): its version, pending save and re-reads, shared with any
   * other editor of the same note (another pane), so they never save over each other.
   */
  const shared = useRef<SharedNote | null>(null);
  /** The tab this editor is shown in, which remembers its cursor's line when it closes (R-3.6.107). */
  const pane = usePane();
  /**
   * The app state the note's widgets are drawn with: held while the tab is kept hidden, so its
   * query, stats and embed widgets load nothing then, and caught up once it is shown (R-3.6.154).
   */
  const [heldState, setHeldState] = useState(appState);
  if (pane.shown && heldState !== appState) setHeldState(appState);
  const widgetState = pane.shown ? appState : heldState;
  /**
   * The tab as the widgets see it: they read only whether it is shown, so it changes only when
   * that does, not as the focus moves between panes (which would draw every widget again).
   */
  const [widgetPane, setWidgetPane] = useState(pane);
  if (widgetPane.shown !== pane.shown) setWidgetPane(pane);
  /** Whether this editor's pane is the active one: page-wide keys and commands act on its note only. */
  const paneActive = useRef(pane.active);
  useEffect(() => {
    paneActive.current = pane.active;
  }, [pane.active]);
  const [state, setState] = useState<"loading" | "ready" | CoreError>("loading");
  const [raw, setRawState] = useState(false);
  /** The toolbar's pressed buttons, from the core's parse of the text (R-3.6.50). */
  const [format, setFormat] = useState<FormatState>(PLAIN);
  const keyboard = useKeyboardPlatform();
  /** The keyboard as it is now, for the tip's announcement, made with the editor. */
  const keyboardRef = useRef(keyboard);
  useEffect(() => {
    keyboardRef.current = keyboard;
  }, [keyboard]);
  /** How the editor gets the core's parse of its text on every edit (R-3.6.49). */
  const parser = useRef<Parser | null>(null);
  const [saveError, setSaveError] = useState<CoreError | null>(null);
  const toastRef = useRef(toast);
  useEffect(() => {
    toastRef.current = toast;
  }, [toast]);
  // The editor is made once per note, but its texts follow the language as it changes or its
  // catalogue loads (R-3.6.5).
  const tRef = useRef(t);
  useEffect(() => {
    tRef.current = t;
  }, [t]);
  /** The error toast as the language is now: the completion that reports with it is made with the editor. */
  const reportErrorRef = useRef(reportError);
  useEffect(() => {
    reportErrorRef.current = reportError;
  }, [reportError]);
  /** The core's check of the procedure the editor holds (R-3.6.165), asked for after each parse. */
  const procedure = useProcedureCheck(path, reportError);
  const checkProcedureRef = useRef(procedure.request);
  useEffect(() => {
    checkProcedureRef.current = procedure.request;
  }, [procedure.request]);
  /** Whether the note is a procedure by that check: the "/" menu then offers Decision, Section and Input (R-3.10.53). */
  const isProcedureRef = useRef(false);
  useEffect(() => {
    isProcedureRef.current = procedure.check !== null;
  }, [procedure.check]);
  /** A new vault revision, for the drop that gives a task an id: the handler is made with the editor. */
  const bumpRef = useRef(bump);
  useEffect(() => {
    bumpRef.current = bump;
  }, [bump]);
  /** What the chips are labelled with: the language and date format as they are now (R-3.6.5). */
  const chipFormat = useRef({ intl, dateFormat });
  useEffect(() => {
    chipFormat.current = { intl, dateFormat };
  }, [intl, dateFormat]);
  /** The text's accessible name, reconfigured as the language or the title changes. */
  const labelCompartment = useRef(new Compartment());
  /** A live session's extensions while one runs (R-3.6.176): Yjs, its undo and others' cursors. */
  const liveCompartment = useRef(new Compartment());
  /** The note's live session in this editor, once the editor is made (R-3.6.176). */
  const liveSession = useRef<LiveSession | null>(null);
  const [liveState, setLiveState] = useState<LiveState>({ kind: "off" });
  const [liveReady, setLiveReady] = useState(false);
  const widgets = useRef(new Map<number, QueryWidgetRoot>());
  const statsWidgets = useRef(new Map<number, StatsWidgetRoot>());
  const embeds = useRef(new Map<number, EmbedWidgetRoot>());
  const noteEmbeds = useRef(new Map<number, NoteEmbedWidgetRoot>());
  const widgetContext = useRef<WidgetContext>({ core, platform, state: widgetState, intl, dates, toast, askOutcome, pane: widgetPane });
  /** The PDF open in the viewer (R-3.6.37). */
  const [viewing, setViewing] = useState<NotePath | null>(null);
  /** The preview card (R-3.6.97): its link, where it goes, and what asked for it. */
  const { card, setCard, leave: leaveCard, pointer: cardPointer, close: closeCard } = useHoverCard<"hover" | "cursor">();
  /** The "Link to…" picker (R-3.6.98): what it was asked for at the selection, and where it goes. */
  const [picker, setPicker] = useState<{ readonly request: LinkRequest; readonly anchor: CardAnchor } | null>(null);
  /** Opens the "Link to…" picker at the editor's selection, from the core's parse of its text (R-3.6.98). */
  const openPickerRef = useRef<(editor: EditorView) => void>(() => undefined);
  useEffect(() => {
    openPickerRef.current = (editor) => {
      const current = parser.current;
      if (current === null) return;
      whenParsed(editor, current, (editorState, model) => {
        const parsed = freshParse(editorState);
        if (parsed === null) return;
        const request = linkRequest(editorState, model, parsed);
        const at = editor.coordsAtPos(request.from) ?? editor.coordsAtPos(editorState.selection.main.head);
        const box = editor.contentDOM.getBoundingClientRect();
        setCard(null);
        setPicker({ request, anchor: at === null ? { left: box.left, top: box.top, bottom: box.top } : { left: at.left, top: at.top, bottom: at.bottom } });
      });
    };
  });
  /**
   * Changes the task on a line through the core (a checkbox, "/date" on a task line): `change`
   * makes the op for it, or null for none, and what to do with the result. Unsaved text is saved
   * first and the note re-read after, keeping what was typed meanwhile (E13).
   */
  const taskOpRef = useRef<(line: number, change: TaskChange) => void>(() => undefined);
  /**
   * The cursor left line `line` (docs/proposals/open-vaults-and-unknown-projects.md §Q6): a task
   * there with a `@project(key)` naming no project asks "Create project “key”?" (`projectAsk`).
   */
  const leftLineRef = useRef<(line: number) => void>(() => undefined);
  /** Where the line the cursor is on starts, to tell when it leaves it. */
  const cursorLineStart = useRef<number | null>(null);
  /** The lines (by their text) answered No or dismissed: not asked about again while they read the same. */
  const dismissedLines = useRef(new Set<string>());
  /** The question about a line's unknown `@project(key)`: its line, its text then, and the key. */
  const [projectAsk, setProjectAsk] = useState<{ readonly line: number; readonly text: string; readonly key: string } | null>(null);
  const projectAsking = useRef(false);
  /** The asks about lines left, waiting for the note to rest (`PROJECT_ASK_REST_MS`), and their timer. */
  const restingAsks = useRef<{ timer: ReturnType<typeof setTimeout> | null; readonly asks: Map<string, () => void> }>({ timer: null, asks: new Map() });
  /** Starts the rest again: the waiting asks run once the note has not changed for `PROJECT_ASK_REST_MS`. */
  const restartProjectRest = useCallback(() => {
    const rest = restingAsks.current;
    if (rest.timer !== null) clearTimeout(rest.timer);
    rest.timer = null;
    if (rest.asks.size === 0) return;
    rest.timer = setTimeout(() => {
      rest.timer = null;
      const asks = [...rest.asks.values()];
      rest.asks.clear();
      for (const ask of asks) ask();
    }, PROJECT_ASK_REST_MS);
  }, []);
  useEffect(
    () => () => {
      const rest = restingAsks.current;
      if (rest.timer !== null) clearTimeout(rest.timer);
      rest.asks.clear();
    },
    [],
  );
  /**
   * "/date" (R-3.6.99): off a task's line, where the picked date goes as text; on one, the task's
   * due date the dialog opens on, and `answer`, which takes the picked date (null clears it) or
   * `undefined` for none.
   */
  const [dateAsk, setDateAsk] = useState<
    | { readonly task: false; readonly at: Tracked }
    | { readonly task: true; readonly due: PlainDate | null; readonly answer: (date: PlainDate | null | undefined) => void }
    | null
  >(null);
  /** "Insert table"'s size picker (R-3.6.66), at the toolbar's button or the "/". */
  const [sizePicker, setSizePicker] = useState<Anchor | null>(null);
  /** The "/" menu's Input name field in a procedure note (R-3.10.53), at the "/", and where `{{name}}` goes. */
  const [inputAsk, setInputAsk] = useState<{ readonly anchor: Anchor; readonly at: Tracked } | null>(null);
  /** A table's row, column or table menu (R-3.6.65), where its "⋯" or its keys opened it. */
  const [tableMenu, setTableMenu] = useState<{ readonly anchor: Anchor; readonly label: string; readonly items: readonly MenuItem[]; readonly onClose: (refocus: boolean) => void } | null>(null);
  /** What the note's polite live region says (a table op's result, R-3.6.65); `id` repeats a same text. */
  const [announcement, setAnnouncement] = useState<{ readonly text: string; readonly id: number }>({ text: "", id: 0 });
  /** The "Make into tasks" tip (R-3.6.136): where it is and for how many items, while it shows. */
  const [tasksTipAt, setTasksTipAt] = useState<{ readonly anchor: Anchor; readonly count: number } | null>(null);
  /** Whether the tip shows, read by the editor's keys as they are pressed. */
  const tasksTipShown = useRef(false);
  /** How many items "Make into tasks" would make tasks of the selection now (the palette's command, R-3.6.136). */
  const [tasksToMakeCount, setTasksToMakeCount] = useState(0);
  /** Runs "Make into tasks" on the editor's selection and says what it did (R-3.6.136). */
  const makeTasksRef = useRef<(editor: EditorView) => void>(() => undefined);
  /** The palette's "Make into tasks" is this editor's own, apart from its table commands. */
  const tasksCommandOwner = `${useId()}-tasks`;
  useEffect(() => {
    makeTasksRef.current = (editor) => {
      const current = parser.current;
      if (current === null) return;
      tasksTipShown.current = false;
      setTasksTipAt(null);
      runMakeIntoTasks(editor, current, (count) => {
        if (count > 0) setAnnouncement((was) => ({ text: t("listTasks.done", { count }), id: was.id + 1 }));
      });
      focusEditor(editor);
    };
  });
  // "Make into tasks" in the one field (R-3.6.54, R-3.6.136), for the active pane's note: listed
  // while it is open, unavailable, with why, while its selection takes in no list item.
  const canMakeTasks = tasksToMakeCount > 0;
  useEffect(() => {
    if (state !== "ready" || !pane.active) {
      publishContextCommands(tasksCommandOwner, null);
      return;
    }
    publishContextCommands(tasksCommandOwner, [
      {
        id: "make-into-tasks",
        group: "actions",
        label: t("listTasks.command"),
        ...(canMakeTasks ? {} : { disabled: t("listTasks.noList") }),
        run: () => {
          if (view.current !== null) makeTasksRef.current(view.current);
        },
      },
    ]);
  }, [state, pane.active, canMakeTasks, t, tasksCommandOwner]);
  useEffect(
    () => () => {
      publishContextCommands(tasksCommandOwner, null);
    },
    [tasksCommandOwner],
  );
  /** The title as it is now, for a table grid's name. */
  const titleRef = useRef("");
  /** The palette's table commands are this editor's own (R-3.6.54). */
  const commandsOwner = useId();
  /**
   * The table commands for the cell the cursor is in, listed in the palette for the active pane's
   * note only, as its link commands are: a hidden kept tab's (R-3.6.109) never edit a table no
   * one sees.
   */
  const tableCommands = useRef<readonly Command[] | null>(null);
  useEffect(() => {
    publishContextCommands(commandsOwner, state === "ready" && pane.active ? tableCommands.current : null);
  }, [state, pane.active, commandsOwner]);
  // A tab that goes out of view with its editor kept (R-3.6.109) remembers its cursor's line now,
  // so a restart opens it there (R-3.6.108); a tab whose editor goes does so as it goes.
  const leaveRef = useRef(pane.leave);
  useEffect(() => {
    leaveRef.current = pane.leave;
  });
  useEffect(() => {
    const left = view.current;
    if (pane.shown || left === null) return;
    leaveRef.current(left.state.doc.lineAt(left.state.selection.main.head).number);
  }, [pane.shown]);
  /** Mod+Shift+V was pressed: the paste that follows keeps its text as it is (R-3.6.65 paste). */
  const plainPaste = useRef(false);
  /** "/" Template (R-3.6.104): where the picked template's text goes, while its picker is open. */
  const [templateAt, setTemplateAt] = useState<Tracked | null>(null);
  /**
   * Where a "/" item's text goes while its picker is open and the core is asked: each kept in
   * place through every change meanwhile (an agent's or sync's write, typing in the other pane),
   * so the text never lands mid-word or in another paragraph.
   */
  const tracked = useRef(new Set<Tracked>());
  const track = (at: number): Tracked => {
    const mark = { pos: at };
    tracked.current.add(mark);
    return mark;
  };
  /** Runs a "/" item once its "/" and filter are gone (R-3.6.99): each an existing action. */
  const slashRef = useRef<(editor: EditorView, id: SlashId, at: number, task: boolean) => void>(() => undefined);
  useEffect(() => {
    slashRef.current = (editor, id, at, task) => {
      const format = (action: FormatAction) => {
        if (parser.current !== null) runFormat(editor, parser.current, action);
      };
      const level = { heading1: 1, heading2: 2, heading3: 3 } as const;
      switch (id) {
        case "link":
          openPickerRef.current(editor);
          return;
        case "taskLink":
          // The task suggestions `[[@` gives (R-3.6.21).
          editor.dispatch({ changes: { from: at, insert: "[[@" }, selection: { anchor: at + 3 }, userEvent: "input.complete" });
          startCompletion(editor);
          return;
        case "heading1":
        case "heading2":
        case "heading3":
          format({ kind: "heading", level: level[id] });
          return;
        case "task":
        case "bullets":
        case "numbers":
          format({ kind: "list", list: id === "task" ? "task" : id === "bullets" ? "bullet" : "ordered" });
          return;
        case "quote":
          format({ kind: "quote" });
          return;
        case "code":
          format({ kind: "codeBlock" });
          return;
        case "table":
          // The size picker, at the "/" (R-3.6.66, R-3.6.99).
          setSizePicker(anchorAtPos(editor, at));
          return;
        case "decision":
        case "section": {
          // The core writes the pattern, the note lint-clean after it (R-3.10.53); one undo step.
          const say = tRef.current;
          const op = id === "section" ? ({ kind: "section" } as const) : { kind: "decision" as const, question: say("slash.decisionQuestion"), yes: say("slash.decisionYes"), no: say("slash.decisionNo"), section: say("slash.decisionSection") };
          runProcedureItem(editor, (text, line) => core.editProcedure(text, line, op)).then(
            (done) => {
              if (done === false) setAnnouncement((was) => ({ text: say("slash.procedureFailed"), id: was.id + 1 }));
            },
            (raw: unknown) => {
              // A note the core can't put it in as asked (R-3.10.53) is said, not reported (E9).
              if (toCoreError(raw).code === "invalid") setAnnouncement((was) => ({ text: say("slash.procedureFailed"), id: was.id + 1 }));
              else reportErrorRef.current(raw);
            },
          );
          return;
        }
        case "input":
          // A name field at the "/" (R-3.10.53), as the table size picker opens there.
          setInputAsk({ anchor: anchorAtPos(editor, at), at: track(at) });
          return;
        case "diagram":
          editor.dispatch({ ...insertDiagram(editor.state), userEvent: "input.format", scrollIntoView: true });
          return;
        case "math":
          editor.dispatch({ ...insertMath(editor.state), userEvent: "input.format", scrollIntoView: true });
          return;
        case "template":
          setTemplateAt(track(at));
          return;
        case "date":
          if (!task) {
            setDateAsk({ task: false, at: track(at) });
            return;
          }
          // On a task's line the date is its due date, set by the core: the dialog opens on the
          // one it has, and "No due date" clears it.
          taskOpRef.current(editor.state.doc.lineAt(at).number, async (ref) => {
            const { task: row } = await core.getTask(ref);
            const date = await new Promise<PlainDate | null | undefined>((answer) => {
              setDateAsk({ task: true, due: row.due, answer });
            });
            return date === undefined ? null : { op: { kind: "set_due", task: ref, due: date } };
          });
          return;
      }
    };
  });
  /** Opens a link as Ctrl/Cmd+click does; set once the editor is made. */
  const openInEditorRef = useRef<(link: LinkRef) => void>(() => undefined);
  const embedOpenersRef = useRef<EmbedOpeners>({ openNote: () => undefined, openLink: () => undefined });
  /** The remote images loaded while this note is open (R-3.6.36): forgotten when it closes. */
  const embedNote = useRef({ vault: vault.id, path, onOpenPdf: setViewing, remote: new Map() as RemoteLoads });
  const openLink = useOpenResolvedLink();
  const openNote = useOpenNote();
  const openLinkIn = useOpenLinkIn();
  const fileInput = useRef<HTMLInputElement>(null);
  const [title, setTitle] = useState("");
  const backlinksId = useId();
  /** The outline (R-3.6.101): the headings of the core's latest parse, and the one the view's top is in. */
  const [headings, setHeadings] = useState<readonly Heading[]>([]);
  const [currentAt, setCurrentAt] = useState<number | null>(null);
  const headingsRef = useRef<readonly Heading[]>([]);
  /** Puts the outline's list and current heading in step with `next` headings and the view as it is. */
  const followOutline = useCallback((editor: EditorView, next: readonly Heading[]) => {
    if (!sameOutline(headingsRef.current, next)) {
      headingsRef.current = next;
      setHeadings(next);
    }
    const at = currentHeading(headingsRef.current, topLine(editor));
    setCurrentAt((was) => (was === at ? was : at));
  }, []);
  /** The outline's popover (R-3.6.101): the formatting toolbar's in the normal view, the note
   * bar's in source mode (below 1,100 px); opened from the one field, Escape returns to the text. */
  const [outlineOpen, setOutlineOpen] = useState(false);
  const [outlineFromCommand, setOutlineFromCommand] = useState(false);
  const openOutline = useCallback((open: boolean) => {
    setOutlineFromCommand(false);
    setOutlineOpen(open);
  }, []);
  // The note's History panel (R-3.6.112), opened from its "…".
  const [historyOpen, setHistoryOpen] = useState(false);
  const bar = useRef<HTMLDivElement>(null);
  const outlineButton = useRef<HTMLButtonElement>(null);
  const outlinePopover = useRef<HTMLDivElement>(null);
  const outlinePopoverId = useId();

  /** Brings this editor to the core's version of the note, keeping the cursor (merge.ts); the
   * shared document calls it for each of its editors. */
  const applyDocument = useCallback((next: NoteDocument) => {
    setTitle(next.parsed.title);
    titleRef.current = next.parsed.title;
    const editor = view.current;
    if (editor === null) return;
    // The editor holds the text with LF line breaks (CodeMirror reads CRLF and CR as breaks): a
    // CR in the change would add a line. The core keeps the file's own endings on save (R-3.1.4).
    const change = minimalChange(editor.state.doc.toString(), asEditorText(next.text));
    // The parse is of the editor's text unless CodeMirror made its line breaks LF: then its
    // offsets are the CRLF text's, so the decorations stay as they were (moved with the change)
    // until the core has parsed the editor's text again.
    const same = !next.text.includes("\r");
    editor.dispatch({
      ...(change === null ? {} : { changes: change }),
      ...(same ? { effects: [setSpecs.of(buildSpecs(next.parsed, next.text)), setParse.of(next.parsed)] } : {}),
      annotations: fromCore.of(true),
    });
    if (!same && parser.current !== null) void requestParse(editor, parser.current);
  }, []);

  /** This editor as a member of the note's one document; `apply` reads the latest `applyDocument`. */
  const applyRef = useRef(applyDocument);
  useEffect(() => {
    applyRef.current = applyDocument;
  }, [applyDocument]);
  const member = useMemo<Member>(
    () => ({
      view: () => view.current,
      apply: (next) => {
        applyRef.current(next);
      },
      saveError: (error) => {
        setSaveError(error);
      },
    }),
    [],
  );

  // What a clicked checkbox does; the widgets call the latest version through this ref.
  const toggleRef = useRef<(task: number, line: number) => void>(() => undefined);
  useEffect(() => {
    leftLineRef.current = (lineNumber) => {
      const editor = view.current;
      const reparse = parser.current;
      if (editor === null || reparse === null || projectAsking.current || lineNumber > editor.state.doc.lines) return;
      const text = editor.state.doc.line(lineNumber).text;
      // Only a line with a project token is worth a parse; the core's parse decides what it holds.
      if (!text.includes("@project(") || dismissedLines.current.has(text)) return;
      // Still there as it was left, and the cursor not back on it.
      const stillThere = (editorView: EditorView | null) =>
        editorView !== null && lineNumber <= editorView.state.doc.lines && editorView.state.doc.line(lineNumber).text === text && editorView.state.doc.lineAt(editorView.state.selection.main.head).number !== lineNumber;
      // Asked once the note rests, never while the user types on (review app-ui-editor#2).
      restingAsks.current.asks.set(`${String(lineNumber)}\n${text}`, () => {
        const resting = view.current;
        if (resting === null || projectAsking.current || !stillThere(resting)) return;
        whenParsed(resting, reparse, (state) => {
          const parsed = freshParse(state);
          if (parsed === null || !stillThere(view.current)) return;
          core.listProjects({ kind: "vault", vault: vault.id }).then(
            (projects) => {
              const key = unknownProjectToken(parsed, lineNumber, projects);
              if (key === null || projectAsking.current || !stillThere(view.current)) return;
              projectAsking.current = true;
              setProjectAsk({ line: lineNumber, text, key });
            },
            (raw: unknown) => {
              reportError(raw);
            },
          );
        });
      });
      restartProjectRest();
    };
    taskOpRef.current = (lineNumber, change) => {
      const run = async () => {
        const note = shared.current;
        if (note === null) return;
        const editsBefore = note.edits;
        // The clicked task is known by its line's text, which a merge keeps, not by its line
        // number, which a merge can move (R-3.10.6).
        const editor = view.current;
        if (editor === null || lineNumber > editor.state.doc.lines) return;
        const clicked = editor.state.doc.line(lineNumber).text;
        // Unsaved text is saved first (R-3.6.20): the op addresses the stored note, and its
        // re-read must not replace text that was never saved. If the save fails, nothing is
        // toggled.
        if (note.dirty() && !(await note.save())) return;
        // The stored note now: the saved text, or the core's merge of it with another writer's
        // change, which can have moved the task.
        const current = await core.readNote(vault.id, path);
        // CodeMirror drops the line separator, `\r\n` included; so must the stored lines (a CRLF note).
        const lines = asEditorText(current.text).split("\n");
        const same = current.parsed.tasks.flatMap((task, at) => (lines[task.location.line - 1] === clicked ? [{ task, at }] : []));
        const found = same.find((c) => c.task.location.line === lineNumber) ?? (same.length === 1 ? same[0] : undefined);
        // Gone, or not told apart from an identical line: toggle nothing rather than another task.
        if (found === undefined) {
          note.applyIfUntouched(current, editsBefore);
          return;
        }
        const { task, at } = found;
        const ref = { vault: vault.id, path, line: task.location.line, id: taskId(current.parsed, at) as TaskId | null };
        const made = await change(ref, task);
        if (made === null) {
          note.applyIfUntouched(current, editsBefore);
          return;
        }
        const result = await core.applyOps(vault.id, [made.op]);
        bump(changeOf([made.op], result, vault.id));
        made.after?.(result);
        // Typed on while the change ran: the editor keeps those keystrokes (E13).
        note.applyIfUntouched(await core.readNote(vault.id, path), editsBefore);
      };
      run().catch((raw: unknown) => {
        setSaveError(toCoreError(raw));
      });
    };
    // The widget's task index is in the parse it was drawn from, which may be stale: unused.
    toggleRef.current = (_task: number, lineNumber: number) => {
      taskOpRef.current(lineNumber, async (ref, task) => {
        const completing = task.status === "open";
        // A task others wait on asks for an Outcome first (R-3.6.71); Cancel completes nothing.
        const op = completing ? await completeOp(ref, null) : { kind: "reopen" as const, task: ref };
        if (op === null) return null;
        return {
          op,
          after: (result) => {
            if (completing) completed(vault.id, result);
          },
        };
      });
    };
  });

  /**
   * The answer about a line's unknown `@project(key)` (§Q6, §Q8): Create project makes it under the
   * name given, keeping `key` as its key so the token matches; Don't add a project takes the token
   * off that task through the core (a minimal write); either, or Cancel, leaves that line unasked
   * while it reads the same.
   */
  const answerProjectAsk = (ask: { readonly line: number; readonly text: string; readonly key: string }, answer: ProjectAnswer | null) => {
    projectAsking.current = false;
    setProjectAsk(null);
    dismissedLines.current.add(ask.text);
    view.current?.focus();
    if (answer === null) return;
    if (answer.kind === "drop") {
      taskOpRef.current(ask.line, (ref) => Promise.resolve({ op: { kind: "update_task", task: ref, changes: [{ kind: "remove", key: "project" }] } }));
      return;
    }
    const op = { kind: "create_project", name: answer.name, folder: answer.folder, key: ask.key } as const;
    core.applyOps(vault.id, [op]).then(
      (result) => {
        bump(changeOf([op], result, vault.id));
        toast({ text: t("addTask.projectCreated", { name: answer.name }) });
      },
      (raw: unknown) => {
        toast({ text: t(ERROR_MESSAGES[toCoreError(raw).code]) });
      },
    );
  };

  // How a Ctrl/Cmd+clicked link opens (R-3.6.13): the editor's handlers call the latest version.
  const openLinkRef = useRef(openLink);
  const openNoteRef = useRef(openNote);
  useEffect(() => {
    openLinkRef.current = openLink;
    openNoteRef.current = openNote;
  }, [openLink, openNote]);

  /** The link to a place the cursor is in or beside (no web link), for the one field's link commands. */
  const [cursorLink, setCursorLink] = useState<LinkRef | null>(null);
  /** The palette's link commands are this editor's own. */
  const linkCommandOwner = `${useId()}-link`;
  // "Open link in new tab" and "Open link to the side" in the one field (R-3.6.54, R-3.6.107), for
  // the active pane's note while its cursor is on a link to a place: the keyboard's way to the
  // preview card's two buttons, which never take focus (R-3.6.97).
  useEffect(() => {
    if (state !== "ready" || !pane.active || cursorLink === null) {
      publishContextCommands(linkCommandOwner, null);
      return;
    }
    publishContextCommands(linkCommandOwner, [
      {
        id: "open-link-in-new-tab",
        group: "actions",
        label: t("link.openInNewTab"),
        run: () => {
          openLinkIn(vault.id, path, cursorLink, "tab");
        },
      },
      {
        id: "open-link-beside",
        group: "actions",
        label: t("link.openBeside"),
        run: () => {
          openLinkIn(vault.id, path, cursorLink, "beside");
        },
      },
    ]);
  }, [state, pane.active, cursorLink, t, openLinkIn, vault.id, path, linkCommandOwner]);
  useEffect(
    () => () => {
      publishContextCommands(linkCommandOwner, null);
    },
    [linkCommandOwner],
  );

  // Adds files to the note and inserts their links at the cursor (R-3.6.38); the widgets and
  // event handlers call the latest version through this ref.
  const attachRef = useRef<(files: readonly File[], pasted: boolean) => void>(() => undefined);
  useEffect(() => {
    attachRef.current = (files, pasted) => {
      const limit = formatSize(intl, MAX_ATTACHMENT_BYTES);
      const { accepted, tooLarge } = prepareFiles(files, pasted, () => t("attach.pastedName", pastedStamp(intl.locale, new Date())));
      const refused = tooLarge[0];
      if (refused !== undefined) toast({ text: t("attach.tooLarge", { name: refused.name, limit }) });
      if (accepted.length === 0) return;
      const noteTitle = shared.current?.doc?.parsed.title ?? path;
      void addFiles(core, vault.id, path, accepted).then(async ({ links, added, failed }) => {
        // Where the links go depends on where the frontmatter ends, from the core's parse of
        // the text as it is now (R-3.6.38).
        if (view.current !== null && links.length > 0 && parser.current !== null && freshParse(view.current.state) === null)
          await requestParse(view.current, parser.current);
        const editor = view.current;
        if (editor !== null && links.length > 0) {
          const { state } = editor;
          const frontmatter = freshParse(state)?.frontmatter ?? null;
          const fmEnd = frontmatter === null ? null : state.doc.lineAt(Math.max(0, new OffsetMap(state.doc.toString()).range(frontmatter.span).to - 1)).to;
          const place = linkInsertion(state.doc, state.selection.main.head, fmEnd, links);
          editor.dispatch({ changes: { from: place.from, insert: place.insert }, selection: EditorSelection.cursor(place.cursor), scrollIntoView: true });
        } else if (links.length > 0) {
          // The note was closed while the files were added: the core appends their links to the
          // end of the note, so no file is left unlinked, and the toast, which outlives the
          // editor, says so (R-3.6.38, E13). Should even that fail, the toast says they are unlinked.
          // append_to_note creates a missing note, so a note deleted or renamed meanwhile (which
          // also closes the editor) is read first and its absence is that failure: the links are
          // not written into a recreated note.
          const names = intl.formatList(added);
          core
            .readNote(vault.id, path)
            .then(() => core.applyOps(vault.id, [{ kind: "append_to_note", path, text: links.join("\n"), heading: null }]))
            .then(
            () => {
              toastRef.current({ text: t("attach.linkedAtEnd", { count: added.length, names, title: noteTitle }) });
            },
            () => {
              toastRef.current({ text: t("attach.notLinked", { count: added.length, names, title: noteTitle }) });
            },
          );
        }
        const first = failed[0];
        if (first !== undefined) toast({ text: refusalText(t, first.name, first.error, limit, t(ERROR_MESSAGES[first.error.code])) });
      });
    };
  });
  useEffect(
    () =>
      onAttachRequest(() => {
        // Only once the note is open: there is nowhere to put the links before. With two panes,
        // the active pane's note takes it (R-3.6.107).
        if (view.current !== null && paneActive.current) fileInput.current?.click();
      }),
    [],
  );
  // "Go to heading…" (R-3.6.101): the active pane's note opens its outline's popover.
  useEffect(
    () =>
      onGoToHeadingRequest(() => {
        if (view.current === null || !paneActive.current) return;
        setOutlineFromCommand(true);
        setOutlineOpen(true);
      }),
    [],
  );

  // Load the note and create the editor: the note's one document is read once, however many
  // editors show it (R-3.6.109); a second editor starts from the text the first holds.
  useEffect(() => {
    let alive = true;
    const one = acquireNote(core, vault.id, path, member);
    shared.current = one;
    one.loaded.then(
      (loaded) => {
        if (!alive || host.current === null) return;
        const held = one.text();
        // The parse is of the text read; another editor's unsaved text gets its own at once.
        const parsedText = held === null || held === asEditorText(loaded.text);
        const note = parsedText ? loaded : { ...loaded, text: held };
        setTitle(note.parsed.title);
        titleRef.current = note.parsed.title;
        let widgetId = 0;
        const shadow = editorShadow(host.current);
        // Ctrl/Cmd-click on a link, in the text or in a drawn table cell, opens it; so does a
        // click on a link in an embedded note, written there (`from`, R-3.6.106).
        const openFrom = (from: NotePath, link: LinkRef) => {
          setCard(null);
          // The core resolves the link (R-3.2.22) in this note's vault; the UI never does.
          // A task link opens the note the task is written in at the task's line, as
          // "where it is written" does in the detail panel (R-3.6.19); a note that can't
          // be read opens at its top, where the editor says why.
          openLinkRef.current(vault.id, from, link, {
            pdf: (_vault, file) => {
              setViewing(file);
            },
            task: (noteVault, note, task) => {
              openNoteRef.current(noteVault, note, task?.location.line);
            },
            // A link the core can't resolve says so, as a task title's link does (R-3.6.19;
            // review question app-ui#1, product owner 2026-11-28).
            missing: () => {
              toastRef.current({ text: tRef.current("task.linkMissing", { target: link.target }) });
            },
          });
        };
        const openInEditor = (link: LinkRef) => {
          openFrom(path, link);
        };
        openInEditorRef.current = openInEditor;
        // An embed's "Open", a double-click on it (R-3.6.106).
        const embedOpeners: EmbedOpeners = {
          openNote: (note, at) => {
            openNoteRef.current(vault.id, note, at);
          },
          openLink: openFrom,
        };
        embedOpenersRef.current = embedOpeners;
        // Every edit is parsed by the core at once, apart from the save's pause (R-3.6.49).
        const reparse: Parser = {
          parse: (text) => core.parseNote(path, text),
          apply: (editorView, parsedDoc, parsed) => {
            if (editorView.state.doc !== parsedDoc) return;
            editorView.dispatch({ effects: [setParse.of(parsed), setSpecs.of(buildSpecs(parsed, parsedDoc.toString()))], annotations: fromCore.of(true) });
          },
        };
        parser.current = reparse;
        // Editing tables in place (R-3.6.65): the core's table ops, the app's menus and words.
        const tableHooks: TableHooks = {
          say: (key, values) => tRef.current(key, values),
          edit: (text, tableLine, op) => core.editTable(text, tableLine, op),
          newTable: (columns, rows) => core.newTable(columns, rows),
          openMenu: (anchor, label, items, onClose) => {
            setTableMenu({ anchor, label, items, onClose });
          },
          announce: (text) => {
            setAnnouncement((was) => ({ text, id: was.id + 1 }));
          },
          format: (editorView, key) => {
            // The cell's caret is the main text's selection, so the formats act on the cell's text.
            if (key === "Mod-k") openPickerRef.current(editorView);
            else runFormat(editorView, reparse, { kind: "inline", style: key === "Mod-b" ? "strong" : "emphasis" });
          },
          copy: (text) => {
            copyText(text).then(
              () => {
                toastRef.current({ text: tRef.current("table.copied") });
              },
              () => {
                toastRef.current({ text: tRef.current("table.copyFailed") });
              },
            );
          },
          noteTitle: () => titleRef.current,
          onCommands: (_view, commands) => {
            tableCommands.current = commands;
            publishContextCommands(commandsOwner, paneActive.current ? commands : null);
          },
          report: (raw) => {
            reportErrorRef.current(raw);
          },
        };
        const editor = new EditorView({
          parent: shadow.mount,
          root: shadow.root,
          state: EditorState.create({
            doc: note.text,
            extensions: [
              history(),
              // Find and replace (R-3.6.56): its Mod+F before the default keys.
              findInNote(findLabels((key, values) => tRef.current(key, values))),
              // Mod+K opens the "Link to…" picker (R-3.6.98).
              formatKeymap(reparse, (editorView) => {
                openPickerRef.current(editorView);
                return true;
              }),
              keymap.of([...defaultKeymap, ...historyKeymap]),
              EditorView.lineWrapping,
              labelCompartment.current.of(EditorView.contentAttributes.of({ "aria-label": tRef.current("editor.label", { title: note.parsed.title }) })),
              liveCompartment.current.of([]),
              livePreview(
                {
                  onToggleTask: (task, at) => {
                    toggleRef.current(task, at);
                  },
                  chipLabel: (token) => chipLabel(token, chipFormat.current.intl, tRef.current, chipFormat.current.dateFormat),
                  checkboxLabel: (checked) => tRef.current(checked ? "editor.reopen" : "editor.complete"),
                  renderEmbed: (container, link, alt) =>
                    mountWidget(embeds.current, (widgetId += 1), container, (root) => ({ root, link, alt }), (widget) => {
                      renderEmbedWidget(widget, widgetContext.current, embedNote.current);
                    }),
                  renderNoteEmbed: (container, spec) =>
                    mountWidget(noteEmbeds.current, (widgetId += 1), container, (root) => ({ root, spec }), (widget) => {
                      renderNoteEmbedWidget(widget, widgetContext.current, embedNote.current, embedOpeners);
                    }),
                  // Getters, read when a code block draws, so the labels follow a language change (R-3.6.5).
                  codeLabels: {
                    get language() {
                      return tRef.current("editor.codeLanguage");
                    },
                    get plain() {
                      return tRef.current("editor.codePlain");
                    },
                  },
                  onOpenLink: openInEditor,
                  chipView: (spec, state) => chipView(spec, state, tRef.current, (items) => chipFormat.current.intl.formatList(items, { type: "conjunction" })),
                  renderDiagram: (container, code) => mountDiagram(container, code, { image: tRef.current("diagram.image"), failed: tRef.current("diagram.failed"), elkUnavailable: tRef.current("diagram.elkUnavailable") }),
                  // The reason is worded as the language is when it is drawn (R-3.6.5).
                  renderMath: (container, tex, source, display) => mountMath(container, tex, source, display, { failed: (reason) => tRef.current("math.failed", { reason }) }),
                  renderStats: (container, block) =>
                    mountWidget(statsWidgets.current, (widgetId += 1), container, (root) => ({ root, block }), (widget) => {
                      renderStatsWidget(widget, widgetContext.current, embedNote.current);
                    }),
                  renderQuery: (container, query) =>
                    mountWidget(widgets.current, (widgetId += 1), container, (root) => ({ root, query }), (widget) => {
                      renderQueryWidget(widget, widgetContext.current, { label: tRef.current("editor.queryLabel") }, embedNote.current);
                    }),
                  table: tableHooks,
                },
                // A CRLF note's parse has the CRLF text's offsets: its decorations come with the
                // parse of the editor's LF text, asked for once the editor is made.
                note.text.includes("\r") || !parsedText ? [] : buildSpecs(note.parsed, note.text),
              ),
              // The chips' states, asked for when a parse's links change (R-3.6.96).
              linkStatesSync((links) => core.linkStates(vault.id, path, links), note.text.includes("\r") || !parsedText ? null : note.parsed),
              // The "Make into tasks" tip's triggers, Escape and Alt+Enter (R-3.6.136).
              tasksTip({
                show: (anchor, count) => {
                  // Said once as it comes, not again as it follows a scroll.
                  if (!tasksTipShown.current) setAnnouncement((was) => ({ text: tRef.current("listTasks.available", { shortcut: tipShortcutWords(tRef.current, keyboardRef.current) }), id: was.id + 1 }));
                  tasksTipShown.current = true;
                  setTasksTipAt({ anchor, count });
                },
                hide: () => {
                  tasksTipShown.current = false;
                  setTasksTipAt(null);
                },
                shown: () => tasksTipShown.current,
                run: (editorView) => {
                  makeTasksRef.current(editorView);
                },
              }),
              // The preview card's triggers, Escape and Mod+Enter (R-3.6.97).
              linkCard({
                show: (link, anchor, source) => {
                  setCard({ link, anchor, source });
                },
                leave: leaveCard,
                close: closeCard,
                open: openInEditor,
              }),
              autocompletion({
                // A short pause after the typing (R-3.6.21, R-3.6.154): the `[[` suggestions are
                // asked for 20 ms after a key; while an answer is coming the next waits for it and
                // then asks for the text as it is then. CodeMirror's default waited 100 ms after each
                // key. Not 0: on the desktop (WebKitGTK) no pause at all left the "/" menu (R-3.6.99)
                // closed every time, its source asked before the "/" was in (linking.e2e.ts, 8 of 8).
                activateOnTypingDelay: 20,
                override: [
                  // The "/" menu (R-3.6.99): offered where a "/" starts something, never in code,
                  // frontmatter, a link, an address or mid-word; anything else types as before.
                  async (context: CompletionContext): Promise<CompletionResult | null> => {
                    const typed = context.matchBefore(/\/[^\s/]*$/u);
                    if (typed === null) return null;
                    const line = context.state.doc.lineAt(typed.from);
                    if (!slashStarts(context.state.sliceDoc(line.from, typed.from))) return null;
                    const current = parser.current;
                    const editing = context.view ?? view.current;
                    if (current === null || editing === null) return null;
                    // Where it is, from the core's parse of the text with the "/" in it.
                    const parsed = await new Promise<ReturnType<typeof freshParse>>((resolve) => {
                      // No parse to be had: the query settles with no menu, so the next "/" starts one.
                      whenParsed(
                        editing,
                        current,
                        (state) => {
                          resolve(state.doc === context.state.doc ? freshParse(state) : null);
                        },
                        () => {
                          resolve(null);
                        },
                      );
                    });
                    if (parsed === null || context.aborted) return null;
                    if (slashBlocked(parsed, context.state.doc.toString(), typed.from)) return null;
                    const items = slashMatches(typed.text.slice(1), (key) => tRef.current(key), chipFormat.current.intl.locale, isProcedureRef.current);
                    // A filter matching nothing closes the menu: the "/" stays as typed.
                    if (items.length === 0) return null;
                    const task = parsed.tasks.some((t) => t.location.line === line.number);
                    return {
                      from: typed.from,
                      filter: false,
                      options: items.map((item) => ({
                        label: tRef.current(item.name),
                        apply: (editor: EditorView, _completion: unknown, from: number, to: number) => {
                          // The "/" and its filter go; the item's edit takes their place.
                          editor.dispatch({ changes: { from, to }, selection: { anchor: from }, userEvent: "input.complete" });
                          slashRef.current(editor, item.id, from, task);
                        },
                      })),
                    };
                  },
                  async (context: CompletionContext): Promise<CompletionResult | null> => {
                    const lineStart = context.state.doc.lineAt(context.pos).from;
                    const found = linkContext(context.state.sliceDoc(lineStart, context.pos));
                    if (found === null) return null;
                    // Links resolve in this note's vault only (R-3.2.22), so only its notes are offered;
                    // the core leaves this note out of them, not its headings or tasks (R-3.2.24).
                    // The first 50 (LINK_SUGGESTIONS): the core ranks them, and sends no more over.
                    const hits = await core.suggest({ kind: "vault", vault: vault.id }, found.query, found.tasks ? ["tasks"] : ["notes", "headings"], path, LINK_SUGGESTIONS);
                    return {
                      from: lineStart + found.offset,
                      filter: false,
                      options: hits.map((hit) => ({
                        label: hit.label,
                        detail: tRef.current(hit.kind === "tasks" ? "editor.hitTask" : hit.kind === "headings" ? "editor.hitHeading" : "editor.hitNote"),
                        // A task without an id is given one first (R-3.6.21); the link goes in where
                        // the completion was, unless the text changed meanwhile.
                        apply:
                          hit.insert !== ""
                            ? `${hit.insert}]]`
                            : (view: EditorView, _completion: unknown, from: number, to: number) => {
                                const before = view.state.doc;
                                void insertFor(core, hit).then(
                                  (insert) => {
                                    if (view.state.doc !== before) return;
                                    view.dispatch({ changes: { from, to, insert: `${insert}]]` }, selection: { anchor: from + insert.length + 2 } });
                                  },
                                  (raw: unknown) => {
                                    reportErrorRef.current(raw);
                                  },
                                );
                              },
                      })),
                    };
                  },
                ],
              }),
              EditorView.updateListener.of((update) => {
                // What was typed here goes to the note's other editors and is saved once; what
                // came from the core or from another editor isn't saved again (R-3.6.109).
                for (const tr of update.transactions) {
                  if (tr.docChanged && tr.annotation(fromCore) !== true && tr.annotation(fromTwin) !== true) one.typed(member, tr.changes);
                }
                if (update.docChanged) for (const mark of tracked.current) mark.pos = update.changes.mapPos(mark.pos);
                const parsed = update.transactions.some((tr) => tr.effects.some((e) => e.is(setParse)));
                // A new text is parsed now; the save waits for its pause (R-3.6.20, R-3.6.49).
                if (update.docChanged && !parsed) void requestParse(update.view, reparse);
                if (parsed) {
                  const fresh = freshParse(update.state);
                  if (fresh !== null) followOutline(update.view, fresh.headings);
                  // The procedure check follows each parse, one at a time (R-3.6.165).
                  checkProcedureRef.current(update.state.doc.toString());
                }
                const states = update.transactions.some((tr) => tr.effects.some((e) => e.is(setLinkStates)));
                if (update.docChanged || update.selectionSet || parsed || states) {
                  // The link to a place at the cursor, for the one field's link commands.
                  const at = placeLinkAt(update.state);
                  setCursorLink((prev) => (prev === null || at === null ? at : linkKey(prev) === linkKey(at) ? prev : at));
                }
                // Typing on keeps a left line's question waiting (review app-ui-editor#2).
                if (update.docChanged) restartProjectRest();
                if (update.docChanged || update.selectionSet) {
                  // The line the cursor was on, where it is in the new text: left when it is not
                  // the line the cursor is on now (§Q6).
                  const now = update.state.doc.lineAt(update.state.selection.main.head);
                  const was = cursorLineStart.current;
                  cursorLineStart.current = now.from;
                  if (was !== null) {
                    const at = Math.min(update.docChanged ? update.changes.mapPos(was, -1) : was, update.state.doc.length);
                    const left = update.state.doc.lineAt(at).number;
                    if (left !== now.number) leftLineRef.current(left);
                  }
                }
                if (update.docChanged || update.selectionSet || parsed) {
                  const model = freshModel(update.state);
                  if (model !== null) {
                    const next = formatState(update.state, model);
                    setFormat((prev) => (sameFormat(prev, next) ? prev : next));
                    setTasksToMakeCount(tasksToMake(update.state, model).length);
                  }
                }
              }),
              EditorView.domEventHandlers({
                // A pasted or dropped file is added to the vault; its link goes in at the cursor.
                // A clipboard with text as well as files (Office, browsers: cells or a selection
                // and a picture of it) pastes the text; only files and no text are attached (R-3.6.38).
                // Text that is only the files' names or paths (a file copied in Finder or a file
                // manager) is not text of its own.
                keydown: (event) => {
                  // Mod+Shift+V pastes as plain text: cells stay text, no table is made (R-3.6.65).
                  plainPaste.current = (event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === "v";
                  return false;
                },
                paste: (event, editorView) => {
                  const plain = plainPaste.current;
                  plainPaste.current = false;
                  // Cells from a spreadsheet or a web page's table (two rows and two columns at
                  // least) paste as a new table (R-3.6.65).
                  if (!plain && event.clipboardData !== null && pasteAsTable(editorView, event.clipboardData)) {
                    event.preventDefault();
                    return true;
                  }
                  const files = [...(event.clipboardData?.files ?? [])];
                  const text = event.clipboardData?.getData("text/plain") ?? "";
                  if (files.length === 0 || !namesOnlyText(text, files.map((f) => f.name))) return false;
                  event.preventDefault();
                  attachRef.current(files, true);
                  return true;
                },
                // A note dragged from the tree or a task from a list is linked where it is dropped
                // (R-3.6.100): nothing moves.
                dragover: (event) => {
                  if (!Array.from(event.dataTransfer?.types ?? []).includes(LINK_DRAG)) return false;
                  event.preventDefault();
                  if (event.dataTransfer !== null) event.dataTransfer.dropEffect = "link";
                  return true;
                },
                drop: (event, editorView) => {
                  const source = linkSourceOf(event.dataTransfer);
                  if (source !== null) {
                    event.preventDefault();
                    // A link resolves only in its own vault (R-3.2.22).
                    if (vaultOf(source) !== vault.id) {
                      toastRef.current({ text: tRef.current("link.otherVault") });
                      return true;
                    }
                    const at = editorView.posAtCoords({ x: event.clientX, y: event.clientY }) ?? editorView.state.selection.main.head;
                    const before = editorView.state.doc;
                    linkTextFor(core, source, () => { bumpRef.current(); }, path).then(
                      (link) => {
                        // Typed on while the core wrote the link: it goes in at the cursor instead.
                        const pos = editorView.state.doc === before ? at : editorView.state.selection.main.head;
                        const from = Math.min(pos, editorView.state.doc.length);
                        editorView.dispatch({ changes: { from, insert: link }, selection: { anchor: from + link.length }, userEvent: "input.drop" });
                        editorView.focus();
                      },
                      (raw: unknown) => {
                        reportErrorRef.current(raw);
                      },
                    );
                    return true;
                  }
                  const files = [...(event.dataTransfer?.files ?? [])];
                  if (files.length === 0) return false;
                  event.preventDefault();
                  const at = editorView.posAtCoords({ x: event.clientX, y: event.clientY });
                  if (at !== null) editorView.dispatch({ selection: EditorSelection.cursor(at) });
                  attachRef.current(files, false);
                  return true;
                },
                click: (event) => {
                  const target = event.target instanceof HTMLElement ? event.target.closest<HTMLElement>(".cm-link") : null;
                  if (target === null || !(event.ctrlKey || event.metaKey)) return false;
                  const link = linkOf(target);
                  if (link !== null) openInEditor(link);
                  return true;
                },
              }),
            ],
          }),
        });
        view.current = editor;
        one.viewMade();
        liveSession.current = new LiveSession({
          note: one,
          view: () => view.current,
          compartment: liveCompartment.current,
          onState: setLiveState,
          report: (raw) => {
            reportErrorRef.current(raw);
          },
          unnamed: tRef.current("live.someone"),
        });
        setLiveReady(true);
        followOutline(editor, note.parsed.headings);
        void requestParse(editor, reparse);
        // Text that couldn't be saved when the note was last left comes back as an edit, saved
        // against the version it was made from, so the core merges it (R-3.10.6, E13).
        const unsaved = one.takeUnsaved();
        if (unsaved !== undefined) {
          const change = minimalChange(note.text, unsaved.text);
          if (change !== null) editor.dispatch({ changes: change });
        }
        if (line !== undefined) {
          const at = editor.state.doc.line(Math.min(line, editor.state.doc.lines)).from;
          editor.dispatch({ selection: EditorSelection.cursor(at), scrollIntoView: true });
        }
        setState("ready");
      },
      (raw: unknown) => {
        if (alive) setState(toCoreError(raw));
      },
    );
    return () => {
      alive = false;
      publishContextCommands(commandsOwner, null);
      const left = view.current;
      // The tab remembers where the cursor was, for when it is shown again (R-3.6.107).
      if (left !== null) pane.leave(left.state.doc.lineAt(left.state.selection.main.head).number);
      // Leaving the note saves what isn't saved yet, also after a save that failed (E13), unless
      // another editor of it stays open (R-3.6.109). If that save fails too, the editor is gone:
      // the text is kept for when the note is opened again, and a toast, which outlives the
      // editor, says so.
      // The same toast says so when the window is to close and the kept text still can't be saved.
      const noteTitle = one.doc?.parsed.title ?? path;
      const leftUnsaved = (code: CoreError["code"]) => {
        toastRef.current({ text: tRef.current("editor.leftUnsaved", { title: noteTitle, reason: tRef.current(ERROR_MESSAGES[code]) }) });
      };
      void one
        .leave(member, (error) => {
          leftUnsaved(error.code);
        })
        ?.then((saved) => {
          if (!saved) leftUnsaved(one.lastSaveError?.code ?? "io");
        });
      // A live session the leave didn't end (none ran, or another editor of the note stays) stops here.
      liveSession.current?.dispose();
      liveSession.current = null;
      shared.current = null;
      view.current?.destroy();
      view.current = null;
    };
    // The editor is created once per note; hooks read the latest callbacks through refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- recreating it would drop the cursor and undo history
  }, [core, vault.id, path]);

  // The note this pane shows, while it is the active one, is this page's presence in the vault,
  // and its live session's (R-3.6.176, R-3.6.178): another pane's note takes over when it is.
  const live = platform.live;
  const liveShown = liveReady && pane.active && pane.shown;
  useEffect(() => {
    const session = liveSession.current;
    if (live === undefined || session === null || !liveShown) return;
    session.connect(live.show(vault.id, path, session));
    return () => {
      session.connect(null);
    };
  }, [live, liveShown, vault.id, path]);

  // Mod+F anywhere on the note's page opens its find bar (R-3.6.56); the editor's own keymap
  // takes it first while the text has focus.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      // With two panes, the active pane's note finds (R-3.6.107).
      if (paneActive.current) openFindFromPage(event, view.current, keyboard === "mac");
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [keyboard]);

  useEffect(() => {
    view.current?.dispatch({ effects: setRaw.of(raw) });
  }, [raw]);

  // The outline's current heading follows scrolling, wherever the scrolling happens (the page or
  // the editor), measured once per animation frame (R-3.6.101).
  useEffect(() => {
    if (state !== "ready") return;
    let frame: number | null = null;
    const measure = () => {
      frame = null;
      const editor = view.current;
      if (editor !== null) followOutline(editor, headingsRef.current);
    };
    const onScroll = () => {
      frame ??= requestAnimationFrame(measure);
    };
    window.addEventListener("scroll", onScroll, { capture: true, passive: true });
    return () => {
      window.removeEventListener("scroll", onScroll, { capture: true });
      if (frame !== null) cancelAnimationFrame(frame);
    };
  }, [state, followOutline]);

  // The note bar's popover closes on a press anywhere else (R-3.6.101), as a menu does; the
  // toolbar's closes itself.
  usePressOutside(
    outlineOpen && raw,
    [outlinePopover, outlineButton],
    () => {
      setOutlineOpen(false);
    },
    "mousedown",
  );

  /** Puts the cursor at a 1-based line and scrolls it to the top of the view (R-3.6.101, R-3.6.165). */
  const goToLine = useCallback((line: number) => {
    const editor = view.current;
    if (editor === null) return false;
    const at = editor.state.doc.line(Math.min(Math.max(line, 1), editor.state.doc.lines)).from;
    editor.dispatch({ selection: EditorSelection.cursor(at), effects: EditorView.scrollIntoView(at, { y: "start" }) });
    editor.focus();
    return true;
  }, []);

  /** Jumps to a heading (R-3.6.101): the cursor at its line, the line at the top of the view. */
  const jumpToHeading = useCallback(
    (index: number) => {
      const heading = headingsRef.current[index];
      if (heading !== undefined && goToLine(heading.line)) setCurrentAt(index);
    },
    [goToLine],
  );

  // The text's accessible name follows the language and the title (R-3.6.5).
  useEffect(() => {
    view.current?.dispatch({ effects: labelCompartment.current.reconfigure(EditorView.contentAttributes.of({ "aria-label": t("editor.label", { title }) })) });
  }, [t, title]);

  // Query widgets follow the app: new revision, locale or theme of answers.
  useEffect(() => {
    widgetContext.current = { core, platform, state: widgetState, intl, dates, toast, askOutcome, pane: widgetPane };
    for (const widget of widgets.current.values()) renderQueryWidget(widget, widgetContext.current, { label: t("editor.queryLabel") }, embedNote.current);
    for (const widget of statsWidgets.current.values()) renderStatsWidget(widget, widgetContext.current, embedNote.current);
    for (const widget of embeds.current.values()) renderEmbedWidget(widget, widgetContext.current, embedNote.current);
    // Embedded notes too: a new revision asks for them again, so they follow their notes (R-3.6.106).
    for (const widget of noteEmbeds.current.values()) renderNoteEmbedWidget(widget, widgetContext.current, embedNote.current, embedOpenersRef.current);
  }, [core, platform, widgetState, intl, dates, toast, askOutcome, widgetPane, t]);

  // A new revision of the vault may change what the chips' links point at (a task completed
  // elsewhere): ask for their states again (R-3.6.96).
  // Links resolve in the note's own vault (R-3.2.22): another vault's change asks nothing.
  const linksRev = useScopedRevision({ kind: "vault", vault: vault.id }, "notes", "files");
  useEffect(() => {
    view.current?.dispatch({ effects: refreshLinkStates.of(null) });
  }, [linksRev]);

  // The vault as the print reads it: its query, stats and note-embed blocks read the vault, so a
  // print prepared before a change elsewhere is not the one printed after it (R-3.6.52; review
  // app-ui#1). Read by `version`, which the print calls when it is asked for.
  const printRev = useScopedRevision({ kind: "vault", vault: vault.id }, "notes", "files", "projects");
  const printRevRef = useRef(printRev);
  useEffect(() => {
    printRevRef.current = printRev;
  }, [printRev]);
  // What printing the note prints (R-3.6.52): its text as it is now, unsaved edits included, as
  // the core parses it.
  const printable = useMemo<Printable | null>(
    () =>
      state === "ready"
        ? {
            prepare: async () => {
              const text = view.current?.state.doc.toString() ?? shared.current?.doc?.text ?? "";
              const parsed = await core.parseNote(path, text);
              // Keyed by the vault's revision: drawn anew after a change, its blocks read the vault again.
              return { title: parsed.title, vault: vault.name, body: <NotePrint key={printRevRef.current} vault={vault.id} path={path} text={text} parsed={parsed} remote={embedNote.current.remote} linkStates={view.current?.state.field(linkStatesField, false) ?? new Map()} /> };
            },
            // What the print is made from: the text (a new value on each change), the chips' states, the remote images loaded and the vault its blocks read.
            version: () => [view.current?.state.doc ?? shared.current?.doc?.text, view.current?.state.field(linkStatesField, false), embedNote.current.remote.size, printRevRef.current],
          }
        : null,
    [state, core, path, vault.id, vault.name],
  );
  useRegisterPrintable(printable);
  const printItems = usePrintItems();
  const copyLink = useCopyLink();
  const bookmarkTarget = useMemo(() => ({ kind: "note" as const, path }), [path]);
  const bookmarkItem = useBookmarkItem(appState, vault.id, bookmarkTarget);
  // "Mark as procedure", or "Start procedure…" and "Unmark as procedure" (R-3.6.117).
  const procedureItems = useProcedureItems(vault.id);

  const backlinks = useLoad(() => core.backlinks(vault.id, path), [core, vault.id, path, linksRev]);
  // After a sync conflict's choice (or its undo) on this note's card, the editor reads the note
  // again: the core tells of no write of its own, and an edit typed meanwhile is kept (E13).
  const rereadNote = useCallback(() => {
    const note = shared.current;
    if (note === null) return;
    const editsBefore = note.edits;
    core.readNote(vault.id, path).then(
      (doc) => {
        note.applyIfUntouched(doc, editsBefore);
      },
      (raw: unknown) => {
        setSaveError(toCoreError(raw));
      },
    );
  }, [core, vault.id, path]);
  // This note's conflict cards (R-3.6.22): its vault's, not another vault's note at the same
  // path; from the lists the whole app shares (SharedConflicts).
  const conflicts = useConflicts();
  const mine = conflicts.callouts.status === "ready" ? conflicts.callouts.value.filter((c) => c.vault === vault.id && c.path === path) : [];
  // A sync tool's copy of this note, or git's markers in it (R-3.6.142).
  const mineSynced = conflicts.synced.status === "ready" ? conflicts.synced.value.filter((c) => c.vault === vault.id && c.path === path) : [];

  if (state !== "loading" && state !== "ready") {
    return state.code === "notFound" ? (
      <EmptyState title={t("editor.notFound")} body={t(ERROR_MESSAGES.notFound)} />
    ) : (
      <CoreErrorMessage error={state} />
    );
  }

  return (
    <div className="note">
      <div className="note__main">
        <div ref={bar} className="note__bar">
          <h1 className="section__title note__title">{title}</h1>
          <button
            type="button"
            className="button"
            disabled={state !== "ready"}
            onClick={() => {
              fileInput.current?.click();
            }}
          >
            {t("attach.button")}
          </button>
          <input
            ref={fileInput}
            type="file"
            multiple
            hidden
            data-testid="attach-input"
            onChange={(event) => {
              const files = [...(event.currentTarget.files ?? [])];
              event.currentTarget.value = "";
              if (files.length > 0) attachRef.current(files, false);
            }}
          />
          {/* In the normal view the outline is the formatting toolbar's (R-3.6.101); in source
              mode, which has no toolbar, it is here. */}
          {state === "ready" && raw && (
            <button
              ref={outlineButton}
              type="button"
              className="button note__outline-button"
              aria-expanded={outlineOpen}
              aria-controls={outlineOpen ? outlinePopoverId : undefined}
              onClick={() => {
                openOutline(!outlineOpen);
              }}
            >
              {t("outline.title")}
            </button>
          )}
          <button
            type="button"
            className="button"
            aria-pressed={raw}
            onClick={() => {
              setRawState((r) => !r);
              // The outline's popover belongs to the toolbar or the note bar: switching closes it.
              setOutlineOpen(false);
            }}
          >
            {t("editor.raw")}
          </button>
          {state === "ready" && (
            <RowMenu
              label={t("print.noteMenu")}
              items={[
                // "Copy link" (R-3.6.100): this note's link, to paste into another note or a task.
                {
                  key: "copyLink",
                  label: t("link.copy"),
                  onSelect: () => {
                    copyLink({ kind: "note", vault: vault.id, path });
                  },
                },
                // "Bookmark" / "Remove bookmark" (R-3.6.105).
                ...(bookmarkItem === null ? [] : [bookmarkItem]),
                ...procedureItems.items(path, title),
                // "History" (R-3.6.112): the note's versions beside it.
                {
                  key: "history",
                  label: t("history.open"),
                  onSelect: () => {
                    setHistoryOpen(true);
                  },
                },
                ...printItems,
              ]}
              className="note__more"
              tabbable
            >
              <span aria-hidden="true">{GLYPHS.more}</span>
            </RowMenu>
          )}
          {procedureItems.dialog}
        </div>
        {outlineOpen && raw && (
          <div ref={outlinePopover} id={outlinePopoverId} className="note__outline-popover">
            <Outline
              headings={headings}
              current={currentAt}
              autoFocus
              onJump={(index) => {
                setOutlineOpen(false);
                jumpToHeading(index);
              }}
              onEscape={() => {
                setOutlineOpen(false);
                // Opened from the one field, or where the button is hidden (a wide window): the text.
                const button = outlineButton.current;
                if (outlineFromCommand || button === null || getComputedStyle(button).display === "none") view.current?.focus();
                else button.focus();
              }}
            />
          </div>
        )}
        {state === "ready" && <EditedBy vault={vault.id} path={path} />}
        {state === "ready" && <LiveHere vault={vault.id} path={path} state={liveState} />}
        {state === "loading" && <p className="section__status">{t("list.loading")}</p>}
        {saveError !== null && (
          <p className="section__status section__status--error" role="alert">
            {t("editor.saveFailed", { reason: t(ERROR_MESSAGES[saveError.code]) })}
          </p>
        )}
        {mineSynced.map((conflict) => (
          <SyncConflictCard key={syncConflictKey(conflict)} conflict={conflict} showNote={false} onWritten={rereadNote} />
        ))}
        {mine.map((conflict) => (
          <ConflictCard key={conflict.id} conflict={conflict} showNote={false} />
        ))}
        {state === "ready" && !raw && (
          <FormatToolbar
            state={format}
            platform={keyboard}
            outline={{
              headings,
              current: currentAt,
              open: outlineOpen,
              onOpenChange: openOutline,
              onJump: jumpToHeading,
              ...(outlineFromCommand
                ? {
                    onEscape: () => {
                      view.current?.focus();
                    },
                  }
                : {}),
            }}
            onAction={(action, button) => {
              const editor = view.current;
              if (editor === null || parser.current === null) return;
              // The Link button opens the "Link to…" picker as Mod+K does (R-3.6.98).
              if (action.kind === "link") {
                openPickerRef.current(editor);
                return;
              }
              // Insert table opens its size picker at the button (R-3.6.66).
              if (action.kind === "table") {
                if (button !== undefined) setSizePicker(anchorOf(button));
                return;
              }
              runFormat(editor, parser.current, action);
              // Back where the typing was: a table cell being edited, else the text.
              focusEditor(editor);
            }}
          />
        )}
        <div ref={host} className="note__editor" />
        {card !== null && (
          <LinkCard
            key={linkKey(card.link)}
            vault={vault.id}
            from={path}
            link={card.link}
            anchor={card.anchor}
            onOpen={() => {
              openInEditorRef.current(card.link);
            }}
            onClose={() => {
              setCard(null);
            }}
            onPointer={cardPointer}
          />
        )}
        {picker !== null && (
          <LinkPicker
            vault={vault.id}
            from={path}
            anchor={picker.anchor}
            text={picker.request.text}
            inTableCell={picker.request.inTableCell}
            onLink={picker.request.onLink}
            onInsert={(link) => {
              const editor = view.current;
              setPicker(null);
              if (editor === null) return;
              editor.dispatch(linkInsertSpec(editor.state, picker.request, link));
              focusEditor(editor);
            }}
            onRemove={() => {
              const editor = view.current;
              setPicker(null);
              if (editor === null || parser.current === null) return;
              // Today's unlink: the link goes, its text stays (R-3.6.50).
              runFormat(editor, parser.current, { kind: "link" });
              editor.focus();
            }}
            onClose={(refocus) => {
              setPicker(null);
              if (refocus && view.current !== null) focusEditor(view.current);
            }}
          />
        )}
        {sizePicker !== null && (
          <TableSizePicker
            anchor={sizePicker}
            onInsert={(columns, rows) => {
              setSizePicker(null);
              const editor = view.current;
              if (editor === null) return;
              insertTable(editor, columns, rows).catch((raw: unknown) => {
                reportErrorRef.current(raw);
              });
            }}
            onClose={(refocus) => {
              setSizePicker(null);
              if (refocus && view.current !== null) focusEditor(view.current);
            }}
          />
        )}
        {inputAsk !== null && (
          <ProcedureInputField
            anchor={inputAsk.anchor}
            onAdd={async (name) => {
              const editor = view.current;
              if (editor === null) return null;
              const done = (refocus: boolean) => {
                tracked.current.delete(inputAsk.at);
                setInputAsk(null);
                if (refocus) focusEditor(editor);
              };
              // Closed (Escape, a press outside) while the core answered: nothing is written, and
              // the focus stays where closing left it (R-3.10.53, R-3.6.99).
              const open = () => tracked.current.has(inputAsk.at);
              try {
                const added = await runProcedureItem(editor, (text, line, column) => core.editProcedure(text, line, { kind: "input", name, column }), () => inputAsk.at.pos, open);
                if (added === null) return null;
                if (!added) setAnnouncement((was) => ({ text: t("slash.procedureFailed"), id: was.id + 1 }));
                done(true);
                return null;
              } catch (raw: unknown) {
                const error = toCoreError(raw);
                // An unexpected failure is reported even when the field was closed meanwhile (E9).
                if (error.code !== "invalid" && error.refusal?.kind !== "inputName") {
                  reportErrorRef.current(raw);
                  if (open()) done(true);
                  return null;
                }
                if (!open()) return null;
                // A name an input can't be is marked on the field, which stays open (R-3.10.53).
                if (error.refusal?.kind === "inputName") return error.refusal.reason;
                setAnnouncement((was) => ({ text: t("slash.procedureFailed"), id: was.id + 1 }));
                done(true);
                return null;
              }
            }}
            onClose={(refocus) => {
              tracked.current.delete(inputAsk.at);
              setInputAsk(null);
              if (refocus && view.current !== null) focusEditor(view.current);
            }}
          />
        )}
        {tableMenu !== null && (
          <AnchoredMenu
            anchor={tableMenu.anchor}
            label={tableMenu.label}
            items={tableMenu.items}
            onClose={(refocus) => {
              setTableMenu(null);
              tableMenu.onClose(refocus);
            }}
          />
        )}
        {tasksTipAt !== null && (
          <MakeTasksTip
            anchor={tasksTipAt.anchor}
            count={tasksTipAt.count}
            platform={keyboard}
            onRun={() => {
              if (view.current !== null) makeTasksRef.current(view.current);
            }}
            onClose={() => {
              tasksTipShown.current = false;
              setTasksTipAt(null);
            }}
          />
        )}
        {/* What a table op did (R-3.6.65) or "Make into tasks" (R-3.6.136), said once by screen readers. */}
        <p className="visually-hidden" role="status" aria-live="polite">
          {announcement.text}
          {announcement.id % 2 === 0 ? "" : REPEAT}
        </p>
        {templateAt !== null && (
          <TemplatePicker
            vault={vault.id}
            title={t("template.insertTitle")}
            onClose={() => {
              tracked.current.delete(templateAt);
              setTemplateAt(null);
              view.current?.focus();
            }}
            onPick={(template) => {
              const at = templateAt;
              setTemplateAt(null);
              // The core fills in the variables, `{{title}}` with this note's (R-3.10.39).
              core.templateText(vault.id, template.path, path).then(
                ({ text, cursor }) => {
                  tracked.current.delete(at);
                  const editor = view.current;
                  if (editor === null) return;
                  editor.dispatch({ ...insertTemplate(editor.state, at.pos, text, cursor), userEvent: "input", scrollIntoView: true });
                  editor.focus();
                },
                (raw: unknown) => {
                  tracked.current.delete(at);
                  toast({ text: t("template.insertFailed", { reason: t(ERROR_MESSAGES[toCoreError(raw).code]) }) });
                  view.current?.focus();
                },
              );
            }}
          />
        )}
        {projectAsk !== null && (
          <CreateProjectDialog
            vault={vault.id}
            name={projectAsk.key}
            onAnswer={(answer) => {
              answerProjectAsk(projectAsk, answer);
            }}
            onCancel={() => {
              answerProjectAsk(projectAsk, null);
            }}
          />
        )}
        {dateAsk !== null && (
          <DueDialog
            initial={dateAsk.task ? dateAsk.due : null}
            clearable={dateAsk.task}
            vault={vault.id}
            title={dateAsk.task ? t("task.dueTitle") : t("slash.dateTitle")}
            onClose={() => {
              if (dateAsk.task) dateAsk.answer(undefined);
              else tracked.current.delete(dateAsk.at);
              setDateAsk(null);
              view.current?.focus();
            }}
            onPick={(date) => {
              const ask = dateAsk;
              setDateAsk(null);
              const editor = view.current;
              editor?.focus();
              if (ask.task) {
                ask.answer(date);
                return;
              }
              tracked.current.delete(ask.at);
              // Off a task's line the date goes in as `YYYY-MM-DD` text, portable and readable
              // by agents; there is no date to clear.
              if (editor === null || date === null) return;
              const at = Math.min(ask.at.pos, editor.state.doc.length);
              editor.dispatch({ changes: { from: at, insert: date }, selection: { anchor: at + date.length }, userEvent: "input" });
            }}
          />
        )}
        {viewing !== null && (
          <PdfViewer
            vault={vault.id}
            path={viewing}
            onClose={() => {
              setViewing(null);
            }}
          />
        )}
      </div>
      {/* Its edge widens or narrows the side panel beside the note (R-3.6.151). */}
      <NoteSideHandle />
      {/* The side panel: the outline (its own landmark, R-3.6.101), then what links here. */}
      <div className="note__side">
        {historyOpen && (
          <HistoryPanel
            vault={vault.id}
            path={path}
            title={title}
            onClose={() => {
              setHistoryOpen(false);
              bar.current?.querySelector<HTMLButtonElement>(".note__more button")?.focus();
            }}
          />
        )}
        {/* On a procedure, its problems and "Writing a procedure" come first (R-3.6.165). */}
        {state === "ready" && (
          <ProcedureHelp
            check={procedure.check}
            onStart={procedureItems.start(path)}
            onGoToLine={(line) => {
              goToLine(line);
            }}
          />
        )}
        {state === "ready" && <Outline headings={headings} current={currentAt} onJump={jumpToHeading} />}
        <aside aria-labelledby={backlinksId}>
          <h2 id={backlinksId} className="note__side-title">
            {t("detail.backlinks")}
          </h2>
          {backlinks.status === "ready" && backlinks.value.length === 0 && <p className="detail__empty">{t("detail.noBacklinks")}</p>}
          {backlinks.status === "ready" && backlinks.value.length > 0 && (
            <ul className="mini-list">
              {[...backlinks.value]
                .sort((a, b) => Number(a.task?.status === "done") - Number(b.task?.status === "done"))
                .map((link) => (
                  // The core lists each line once (R-3.6.166), so path and line are unique.
                  <li key={`${link.path}:${String(link.line)}`}>
                    <a href={formatHash({ section: "notes", path: link.path, line: link.line, ...inVault(link.vault) })}>{link.task?.title ?? link.title}</a>
                    <span className="list__detail">{link.task === null ? link.excerpt : link.title}</span>
                  </li>
                ))}
            </ul>
          )}
        </aside>
        {/* The local graph (R-3.6.125): this note, its links both ways, its tasks. */}
        {state === "ready" && <LocalGraph vault={vault.id} path={path} title={title} />}
      </div>
    </div>
  );
}

export default NoteEditor;
