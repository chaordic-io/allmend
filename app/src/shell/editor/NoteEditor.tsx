// The note editor (06 "Notes"): CodeMirror 6 with live preview from the core's spans, clickable
// checkboxes, `[[` autocomplete, a raw-source toggle, the backlinks panel, conflict cards, and
// external edits merged in without losing the cursor. Loaded lazily (review-context: performance).
import { EditedBy } from "../agents/EditedBy";
import { autocompletion, startCompletion, type CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { Annotation, Compartment, EditorSelection, EditorState } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { IntlProvider, useIntl } from "react-intl";
import type { CoreApi } from "../../core/api";
import { CoreProvider, useCore } from "../../core/CoreProvider";
import { CoreError, toCoreError } from "../../core/errors";
import type { ApplyResult, ContentHash, LinkRef, NoteDocument, NotePath, Op, PlainDate, Task, TaskId, TaskRef, VaultId, VaultSummary } from "../../core/types";
import type { PlatformApi } from "../../platform/api";
import { PlatformProvider, usePlatform } from "../../platform/PlatformProvider";
import { addFiles, linkInsertion, onAttachRequest, prepareFiles, refusalOf } from "../attachments/attach";
import { OffsetMap } from "../../core/spans";
import { AttachmentEmbed, PdfViewer, type RemoteLoads } from "../attachments/Attachments";
import { useOpenNote, useOpenResolvedLink } from "../openLink";
import { formatSize, MAX_ATTACHMENT_BYTES, namesOnlyText, pastedStamp } from "../attachments/files";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { AppStateProvider, useAppState, useInVault, type AppState } from "../AppState";
import { ConflictCard } from "../ConflictCard";
import { EmptyState } from "../EmptyState";
import { registerEditor } from "./openEditor";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { ERROR_MESSAGES } from "../errors";
import { ToastBridge, useToast, type ToastMessage } from "../Toast";
import { useLoad } from "../useLoad";
import { TaskQueryView } from "../views/TaskSection";
import { chipLabel } from "./chips";
import { formatKeymap, freshModel, freshParse, requestParse, runFormat, setParse, whenParsed, type FormatAction, type Parser } from "./editorFormat";
import { insertDiagram, slashBlocked, slashMatches, slashStarts, type SlashId } from "./slashMenu";
import { DueDialog } from "../tasks/TaskDialogs";
import { linkInsertSpec, linkRequest, type LinkRequest } from "./linkPick";
import { LinkPicker } from "../links/LinkPicker";
import { useHoverCard } from "../links/useHoverCard";
import { FormatToolbar } from "./FormatToolbar";
import { findInNote, findLabels, openFindFromPage } from "./findPanel";
import { formatState, PLAIN, type FormatState } from "./formatting";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { mountDiagram } from "./diagram";
import { linkOf, livePreview, setRaw, setSpecs } from "./livePreview";
import { chipView, linkKey, linkStatesField, linkStatesSync, refreshLinkStates } from "./linkChips";
import { linkCard, type CardAnchor } from "./linkCard";
import { LinkCard } from "../links/LinkCard";
import { LINK_DRAG, linkSourceOf, linkTextFor, useCopyLink, vaultOf } from "../links/copyLink";
import { minimalChange } from "./merge";
import { editorShadow } from "./shadow";
import { useCompletionToast } from "../tasks/useTaskActions";
import { buildSpecs, taskId } from "./specs";
import { keepUnsaved, takeUnsaved } from "./unsaved";
import { useDateFormat } from "../../i18n/I18nProvider";
import { GLYPHS } from "../format";
import { useRegisterPrintable, type Printable } from "../print/printing";
import { NotePrint } from "../print/PrintViews";
import { usePrintItems } from "../print/usePrint";
import { RowMenu } from "../tasks/RowMenu";
import { insertFor } from "../links/insertFor";
import { linkContext } from "../linkContext";
import { OutcomeBridge, useAskOutcome, useCompleteOp } from "../tasks/Outcome";

/** Marks changes that came from the core, so they aren't saved back. */
const fromCore = Annotation.define<boolean>();

/** What a change to a line's task does: its op, and what follows the result (see `taskOpRef`). */
type TaskChange = (ref: TaskRef, task: Task) => Promise<{ readonly op: Op; readonly after?: (result: ApplyResult) => void } | null>;

function sameFormat(a: FormatState, b: FormatState): boolean {
  return (Object.keys(a) as (keyof FormatState)[]).every((key) => a[key] === b[key]);
}

/** `text` as CodeMirror holds it: every line break (CRLF, CR or LF) as LF. */
export function asEditorText(text: string): string {
  return text.replace(/\r\n?/g, "\n");
}

/** How long the editor waits after typing before it saves. */
export const SAVE_DELAY_MS = 800;


interface QueryWidgetRoot {
  readonly root: Root;
  readonly query: string;
}

interface WidgetContext {
  readonly core: CoreApi;
  readonly platform: PlatformApi;
  readonly state: AppState;
  readonly intl: ReturnType<typeof useIntl>;
  readonly toast: (message: ToastMessage) => void;
  /** The app's Outcome dialog (R-3.6.71), for a task completed in a query block's list. */
  readonly askOutcome: ReturnType<typeof useAskOutcome>;
}

interface EmbedWidgetRoot {
  readonly root: Root;
  readonly link: LinkRef;
  readonly alt: string;
}

/** An embedded file (R-3.6.36): its own React root, as a query widget is, with the app's contexts. */
function renderEmbedWidget(widget: EmbedWidgetRoot, context: WidgetContext, note: { vault: VaultId; path: NotePath; onOpenPdf: (path: NotePath) => void; remote: RemoteLoads }) {
  widget.root.render(
    <IntlProvider locale={context.intl.locale} defaultLocale="en-US" messages={context.intl.messages}>
      <CoreProvider core={context.core}>
        <PlatformProvider platform={context.platform}>
          <ToastBridge show={context.toast}>
            <AttachmentEmbed vault={note.vault} from={note.path} link={widget.link} alt={widget.alt} onOpenPdf={note.onOpenPdf} revision={context.state.revision} remote={note.remote} />
          </ToastBridge>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>,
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
            <ToastBridge show={context.toast}>
              <OutcomeBridge ask={context.askOutcome}>
                <TaskQueryView query={{ kind: "query", text: widget.query }} label={labels.label} emptyTitle="editor.queryEmpty" emptyBody="editor.queryEmptyBody" listKey={listKey} />
              </OutcomeBridge>
            </ToastBridge>
          </AppStateProvider>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>,
  );
}

export function NoteEditor({ vault, path, line }: { readonly vault: VaultSummary; readonly path: NotePath; readonly line?: number }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const core = useCore();
  const reportError = useReportError();
  const platform = usePlatform();
  const appState = useAppState();
  const inVault = useInVault();
  const { revision, bump } = appState;
  const toast = useToast();
  const completed = useCompletionToast();
  const completeOp = useCompleteOp();
  const askOutcome = useAskOutcome();
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const doc = useRef<NoteDocument | null>(null);
  const hash = useRef<ContentHash | null>(null);
  const saveTimer = useRef<number | null>(null);
  /** Counts local edits, so a save's re-read doesn't overwrite edits made while it ran. */
  const edits = useRef(0);
  /** `edits` as of the last save that reached the core: fewer means unsaved text (E13). */
  const savedEdits = useRef(0);
  const dirty = () => saveTimer.current !== null || edits.current !== savedEdits.current;
  const [state, setState] = useState<"loading" | "ready" | CoreError>("loading");
  const [raw, setRawState] = useState(false);
  /** The toolbar's pressed buttons, from the core's parse of the text (R-3.6.50). */
  const [format, setFormat] = useState<FormatState>(PLAIN);
  const keyboard = useKeyboardPlatform();
  /** How the editor gets the core's parse of its text on every edit (R-3.6.49). */
  const parser = useRef<Parser | null>(null);
  const [saveError, setSaveError] = useState<CoreError | null>(null);
  /** The last failed save's error, for the toast when leaving the note fails to save. */
  const lastSaveError = useRef<CoreError | null>(null);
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
  const widgets = useRef(new Map<number, QueryWidgetRoot>());
  const embeds = useRef(new Map<number, EmbedWidgetRoot>());
  const widgetContext = useRef<WidgetContext>({ core, platform, state: appState, intl, toast, askOutcome });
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
   * "/date" (R-3.6.99): off a task's line, where the picked date goes as text; on one, the task's
   * due date the dialog opens on, and `answer`, which takes the picked date (null clears it) or
   * `undefined` for none.
   */
  const [dateAsk, setDateAsk] = useState<
    | { readonly task: false; readonly at: number }
    | { readonly task: true; readonly due: PlainDate | null; readonly answer: (date: PlainDate | null | undefined) => void }
    | null
  >(null);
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
          format({ kind: "table" });
          return;
        case "diagram":
          editor.dispatch({ ...insertDiagram(editor.state), userEvent: "input.format", scrollIntoView: true });
          return;
        case "date":
          if (!task) {
            setDateAsk({ task: false, at });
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
  /** The remote images loaded while this note is open (R-3.6.36): forgotten when it closes. */
  const embedNote = useRef({ vault: vault.id, path, onOpenPdf: setViewing, remote: new Map() as RemoteLoads });
  const openLink = useOpenResolvedLink();
  const openNote = useOpenNote();
  const fileInput = useRef<HTMLInputElement>(null);
  const [title, setTitle] = useState("");
  const backlinksId = useId();

  /** Brings the editor to the core's version of the note, keeping the cursor (merge.ts). */
  const applyDocument = useCallback((next: NoteDocument) => {
    doc.current = next;
    hash.current = next.hash;
    setTitle(next.parsed.title);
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

  /** `applyDocument`, unless the user typed since `editsBefore` or has unsaved text: then the
   * editor keeps its text, and the pending save merges it with the core's version (E13). */
  const applyIfUntouched = useCallback(
    (next: NoteDocument, editsBefore: number) => {
      const unsaved = saveTimer.current !== null || edits.current !== savedEdits.current;
      if (edits.current === editsBefore && !unsaved) applyDocument(next);
    },
    [applyDocument],
  );

  /** Saves the editor's text; resolves to whether it reached the core. */
  const save = useCallback(async (): Promise<boolean> => {
    if (saveTimer.current !== null) window.clearTimeout(saveTimer.current);
    saveTimer.current = null;
    const editor = view.current;
    const expected = hash.current;
    if (editor === null || expected === null) return false;
    const text = editor.state.doc.toString();
    const editsAtSave = edits.current;
    try {
      await core.applyOps(vault.id, [{ kind: "write_note", vault: vault.id, path, expected, text }]);
      savedEdits.current = Math.max(savedEdits.current, editsAtSave);
      setSaveError(null);
      // The core's parse of what was saved gives fresh spans.
      const fresh = await core.readNote(vault.id, path);
      if (edits.current === editsAtSave) applyDocument(fresh);
      // Typed on meanwhile: the editor now holds `text` plus those keystrokes. Its base moves to
      // what was saved only when that is `text` itself. If the core merged in another writer's
      // change, the editor doesn't show it, so the base stays where it was and the next save
      // merges again, keeping that change (R-3.10.6, E13).
      else if (asEditorText(fresh.text) === text) hash.current = fresh.hash;
      return true;
    } catch (raw: unknown) {
      // The text stays in the editor; the next edit, leaving the note or an outside change
      // tries again (never lose an edit, E13).
      const error = toCoreError(raw);
      lastSaveError.current = error;
      setSaveError(error);
      return false;
    }
  }, [core, vault.id, path, applyDocument]);

  // The notes tree saves this note's unsaved text before it renames, moves or deletes it (E13).
  useEffect(
    () =>
      registerEditor(vault.id, path, async () => {
        const unsaved = saveTimer.current !== null || edits.current !== savedEdits.current;
        if (!unsaved || (await save())) return null;
        return lastSaveError.current ?? new CoreError("io");
      }),
    [vault.id, path, save],
  );

  const scheduleSave = useCallback(() => {
    edits.current += 1;
    if (saveTimer.current !== null) window.clearTimeout(saveTimer.current);
    saveTimer.current = window.setTimeout(() => void save(), SAVE_DELAY_MS);
  }, [save]);

  // What a clicked checkbox does; the widgets call the latest version through this ref.
  const toggleRef = useRef<(task: number, line: number) => void>(() => undefined);
  useEffect(() => {
    taskOpRef.current = (lineNumber, change) => {
      const run = async () => {
        const editsBefore = edits.current;
        // The clicked task is known by its line's text, which a merge keeps, not by its line
        // number, which a merge can move (R-3.10.6).
        const editor = view.current;
        if (editor === null || lineNumber > editor.state.doc.lines) return;
        const clicked = editor.state.doc.line(lineNumber).text;
        // Unsaved text is saved first (R-3.6.20): the op addresses the stored note, and its
        // re-read must not replace text that was never saved. If the save fails, nothing is
        // toggled.
        if (dirty() && !(await save())) return;
        // The stored note now: the saved text, or the core's merge of it with another writer's
        // change, which can have moved the task.
        const current = await core.readNote(vault.id, path);
        // CodeMirror drops the line separator, `\r\n` included; so must the stored lines (a CRLF note).
        const lines = asEditorText(current.text).split("\n");
        const same = current.parsed.tasks.flatMap((task, at) => (lines[task.location.line - 1] === clicked ? [{ task, at }] : []));
        const found = same.find((c) => c.task.location.line === lineNumber) ?? (same.length === 1 ? same[0] : undefined);
        // Gone, or not told apart from an identical line: toggle nothing rather than another task.
        if (found === undefined) {
          applyIfUntouched(current, editsBefore);
          return;
        }
        const { task, at } = found;
        const ref = { vault: vault.id, path, line: task.location.line, id: taskId(current.parsed, at) as TaskId | null };
        const made = await change(ref, task);
        if (made === null) {
          applyIfUntouched(current, editsBefore);
          return;
        }
        const result = await core.applyOps(vault.id, [made.op]);
        bump();
        made.after?.(result);
        // Typed on while the change ran: the editor keeps those keystrokes (E13).
        applyIfUntouched(await core.readNote(vault.id, path), editsBefore);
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

  // How a Ctrl/Cmd+clicked link opens (R-3.6.13): the editor's handlers call the latest version.
  const openLinkRef = useRef(openLink);
  const openNoteRef = useRef(openNote);
  useEffect(() => {
    openLinkRef.current = openLink;
    openNoteRef.current = openNote;
  }, [openLink, openNote]);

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
      const noteTitle = doc.current?.parsed.title ?? path;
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
        if (first !== undefined) {
          const refusal = refusalOf(first.error, first.name);
          toast({
            text:
              refusal === "tooLarge"
                ? t("attach.tooLarge", { name: first.name, limit })
                : refusal === "isNote"
                  ? t("attach.isNote", { name: first.name })
                  : t("attach.failed", { name: first.name, reason: t(ERROR_MESSAGES[first.error.code]) }),
          });
        }
      });
    };
  });
  useEffect(
    () =>
      onAttachRequest(() => {
        // Only once the note is open: there is nowhere to put the links before.
        if (view.current !== null) fileInput.current?.click();
      }),
    [],
  );

  // Load the note and create the editor.
  useEffect(() => {
    let alive = true;
    core.readNote(vault.id, path).then(
      (note) => {
        if (!alive || host.current === null) return;
        doc.current = note;
        hash.current = note.hash;
        setTitle(note.parsed.title);
        let widgetId = 0;
        const shadow = editorShadow(host.current);
        // Ctrl/Cmd-click on a link, in the text or in a drawn table cell, opens it.
        const openInEditor = (link: LinkRef) => {
          setCard(null);
          // The core resolves the link (R-3.2.22) in this note's vault; the UI never does.
          // A task link opens the note the task is written in at the task's line, as
          // "where it is written" does in the detail panel (R-3.6.19); a note that can't
          // be read opens at its top, where the editor says why.
          openLinkRef.current(vault.id, path, link, {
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
        openInEditorRef.current = openInEditor;
        // Every edit is parsed by the core at once, apart from the save's pause (R-3.6.49).
        const reparse: Parser = {
          parse: (text) => core.parseNote(path, text),
          apply: (editorView, parsedDoc, parsed) => {
            if (editorView.state.doc !== parsedDoc) return;
            editorView.dispatch({ effects: [setParse.of(parsed), setSpecs.of(buildSpecs(parsed, parsedDoc.toString()))], annotations: fromCore.of(true) });
          },
        };
        parser.current = reparse;
        const editor = new EditorView({
          parent: shadow.mount,
          root: shadow.root,
          state: EditorState.create({
            doc: note.text,
            extensions: [
              history(),
              // Find and replace (R-3.6.56): its Mod+F before the default keys.
              findInNote(findLabels(t)),
              // Mod+K opens the "Link to…" picker (R-3.6.98).
              formatKeymap(reparse, (editorView) => {
                openPickerRef.current(editorView);
                return true;
              }),
              keymap.of([...defaultKeymap, ...historyKeymap]),
              EditorView.lineWrapping,
              labelCompartment.current.of(EditorView.contentAttributes.of({ "aria-label": tRef.current("editor.label", { title: note.parsed.title }) })),
              livePreview(
                {
                  onToggleTask: (task, at) => {
                    toggleRef.current(task, at);
                  },
                  chipLabel: (token) => chipLabel(token, chipFormat.current.intl, tRef.current, chipFormat.current.dateFormat),
                  checkboxLabel: (checked) => tRef.current(checked ? "editor.reopen" : "editor.complete"),
                  renderEmbed: (container, link, alt) => {
                    widgetId += 1;
                    const id = widgetId;
                    const widget = { root: createRoot(container), link, alt };
                    embeds.current.set(id, widget);
                    renderEmbedWidget(widget, widgetContext.current, embedNote.current);
                    return () => {
                      embeds.current.delete(id);
                      // Unmounting revokes the image's blob: URL; after CodeMirror's own update.
                      queueMicrotask(() => {
                        widget.root.unmount();
                      });
                    };
                  },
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
                  renderQuery: (container, query) => {
                    widgetId += 1;
                    const id = widgetId;
                    const widget = { root: createRoot(container), query };
                    widgets.current.set(id, widget);
                    renderQueryWidget(widget, widgetContext.current, { label: tRef.current("editor.queryLabel") }, embedNote.current);
                    return () => {
                      widgets.current.delete(id);
                      // CodeMirror destroys widgets during its own updates; unmount afterwards.
                      queueMicrotask(() => {
                        widget.root.unmount();
                      });
                    };
                  },
                },
                // A CRLF note's parse has the CRLF text's offsets: its decorations come with the
                // parse of the editor's LF text, asked for once the editor is made.
                note.text.includes("\r") ? [] : buildSpecs(note.parsed, note.text),
              ),
              // The chips' states, asked for when a parse's links change (R-3.6.96).
              linkStatesSync((links) => core.linkStates(vault.id, path, links), note.text.includes("\r") ? null : note.parsed),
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
                    const items = slashMatches(typed.text.slice(1), (key) => tRef.current(key), chipFormat.current.intl.locale);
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
                    // Links resolve in this note's vault only (R-3.2.22), so only its notes are offered.
                    const hits = await core.suggest({ kind: "vault", vault: vault.id }, found.query, found.tasks ? ["tasks"] : ["notes", "headings"]);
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
                if (update.docChanged && !update.transactions.some((tr) => tr.annotation(fromCore) === true)) scheduleSave();
                const parsed = update.transactions.some((tr) => tr.effects.some((e) => e.is(setParse)));
                // A new text is parsed now; the save waits for its pause (R-3.6.20, R-3.6.49).
                if (update.docChanged && !parsed) void requestParse(update.view, reparse);
                if (update.docChanged || update.selectionSet || parsed) {
                  const model = freshModel(update.state);
                  if (model !== null) {
                    const next = formatState(update.state, model);
                    setFormat((prev) => (sameFormat(prev, next) ? prev : next));
                  }
                }
              }),
              EditorView.domEventHandlers({
                // A pasted or dropped file is added to the vault; its link goes in at the cursor.
                // A clipboard with text as well as files (Office, browsers: cells or a selection
                // and a picture of it) pastes the text; only files and no text are attached (R-3.6.38).
                // Text that is only the files' names or paths (a file copied in Finder or a file
                // manager) is not text of its own.
                paste: (event) => {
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
        void requestParse(editor, reparse);
        // Text that couldn't be saved when the note was last left comes back as an edit, saved
        // against the version it was made from, so the core merges it (R-3.10.6, E13).
        const unsaved = takeUnsaved(vault.id, path);
        if (unsaved !== undefined) {
          hash.current = unsaved.expected;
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
      // Leaving the note saves what isn't saved yet, also after a save that failed (E13). If that
      // save fails too, the editor is gone: the text is kept for when the note is opened again,
      // and a toast, which outlives the editor, says so.
      const left = view.current;
      const expected = hash.current;
      if (dirty() && left !== null && expected !== null) {
        const text = left.state.doc.toString();
        const noteTitle = doc.current?.parsed.title ?? path;
        void save().then((saved) => {
          if (saved) return;
          keepUnsaved(vault.id, path, { text, expected });
          toastRef.current({ text: tRef.current("editor.leftUnsaved", { title: noteTitle, reason: tRef.current(ERROR_MESSAGES[lastSaveError.current?.code ?? "io"]) }) });
        });
      }
      view.current?.destroy();
      view.current = null;
    };
    // The editor is created once per note; hooks read the latest callbacks through refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- recreating it would drop the cursor and undo history
  }, [core, vault.id, path]);

  // Mod+F anywhere on the note's page opens its find bar (R-3.6.56); the editor's own keymap
  // takes it first while the text has focus.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      openFindFromPage(event, view.current, keyboard === "mac");
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [keyboard]);

  // A change from elsewhere (an agent, another editor): save pending edits first, then merge.
  useEffect(
    () =>
      core.subscribe((event) => {
        // Every vault has an `Inbox.md`: only this vault's change to this note counts.
        if (event.kind !== "vaultChanged" || event.vault !== vault.id || !event.paths.includes(path)) return;
        const refresh = async () => {
          // Unsaved text (pending, or left by a failed save) is saved first: the core merges it
          // with the outside change; re-reading instead would replace it (E13).
          if (dirty()) {
            await save();
            return;
          }
          const editsBefore = edits.current;
          // Typed on while the note was read: those keystrokes stay, and their save merges (E13).
          applyIfUntouched(await core.readNote(vault.id, path), editsBefore);
        };
        refresh().catch((raw: unknown) => {
          setSaveError(toCoreError(raw));
        });
      }),
    [core, vault.id, path, save, applyIfUntouched],
  );

  useEffect(() => {
    view.current?.dispatch({ effects: setRaw.of(raw) });
  }, [raw]);

  // The text's accessible name follows the language and the title (R-3.6.5).
  useEffect(() => {
    view.current?.dispatch({ effects: labelCompartment.current.reconfigure(EditorView.contentAttributes.of({ "aria-label": t("editor.label", { title }) })) });
  }, [t, title]);

  // Query widgets follow the app: new revision, locale or theme of answers.
  useEffect(() => {
    widgetContext.current = { core, platform, state: appState, intl, toast, askOutcome };
    for (const widget of widgets.current.values()) renderQueryWidget(widget, widgetContext.current, { label: t("editor.queryLabel") }, embedNote.current);
    for (const widget of embeds.current.values()) renderEmbedWidget(widget, widgetContext.current, embedNote.current);
  }, [core, platform, appState, intl, toast, askOutcome, t]);

  // A new revision of the vault may change what the chips' links point at (a task completed
  // elsewhere): ask for their states again (R-3.6.96).
  useEffect(() => {
    view.current?.dispatch({ effects: refreshLinkStates.of(null) });
  }, [revision]);

  // What printing the note prints (R-3.6.52): its text as it is now, unsaved edits included, as
  // the core parses it.
  const printable = useMemo<Printable | null>(
    () =>
      state === "ready"
        ? {
            prepare: async () => {
              const text = view.current?.state.doc.toString() ?? doc.current?.text ?? "";
              const parsed = await core.parseNote(path, text);
              return { title: parsed.title, vault: vault.name, body: <NotePrint vault={vault.id} path={path} text={text} parsed={parsed} remote={embedNote.current.remote} linkStates={view.current?.state.field(linkStatesField, false) ?? new Map()} /> };
            },
          }
        : null,
    [state, core, path, vault.id, vault.name],
  );
  useRegisterPrintable(printable);
  const printItems = usePrintItems();
  const copyLink = useCopyLink();

  const backlinks = useLoad(() => core.backlinks(vault.id, path), [core, vault.id, path, revision]);
  // This note's conflict cards (R-3.6.22): its vault's, not another vault's note at the same path.
  const conflicts = useLoad(() => core.listConflicts({ kind: "vault", vault: vault.id }), [core, vault.id, revision]);
  const mine = conflicts.status === "ready" ? conflicts.value.filter((c) => c.vault === vault.id && c.path === path) : [];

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
        <div className="note__bar">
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
          <button
            type="button"
            className="button"
            aria-pressed={raw}
            onClick={() => {
              setRawState((r) => !r);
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
                ...printItems,
              ]}
              className="note__more"
              tabbable
            >
              <span aria-hidden="true">{GLYPHS.more}</span>
            </RowMenu>
          )}
        </div>
        {state === "ready" && <EditedBy vault={vault.id} path={path} />}
        {state === "loading" && <p className="section__status">{t("list.loading")}</p>}
        {saveError !== null && (
          <p className="section__status section__status--error" role="alert">
            {t("editor.saveFailed", { reason: t(ERROR_MESSAGES[saveError.code]) })}
          </p>
        )}
        {mine.map((conflict) => (
          <ConflictCard key={conflict.id} conflict={conflict} showNote={false} />
        ))}
        {state === "ready" && !raw && (
          <FormatToolbar
            state={format}
            platform={keyboard}
            onAction={(action) => {
              const editor = view.current;
              if (editor === null || parser.current === null) return;
              // The Link button opens the "Link to…" picker as Mod+K does (R-3.6.98).
              if (action.kind === "link") {
                openPickerRef.current(editor);
                return;
              }
              runFormat(editor, parser.current, action);
              editor.focus();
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
              editor.focus();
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
              if (refocus) view.current?.focus();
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
              // Off a task's line the date goes in as `YYYY-MM-DD` text, portable and readable
              // by agents; there is no date to clear.
              if (editor === null || date === null) return;
              const at = Math.min(ask.at, editor.state.doc.length);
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
      <aside className="note__side" aria-labelledby={backlinksId}>
        <h2 id={backlinksId} className="note__side-title">
          {t("detail.backlinks")}
        </h2>
        {backlinks.status === "ready" && backlinks.value.length === 0 && <p className="detail__empty">{t("detail.noBacklinks")}</p>}
        {backlinks.status === "ready" && backlinks.value.length > 0 && (
          <ul className="mini-list">
            {[...backlinks.value]
              .sort((a, b) => Number(a.task?.status === "done") - Number(b.task?.status === "done"))
              .map((link) => (
                <li key={`${link.path}:${String(link.line)}`}>
                  <a href={formatHash({ section: "notes", path: link.path, line: link.line, ...inVault(link.vault) })}>{link.task?.title ?? link.title}</a>
                  <span className="list__detail">{link.task === null ? link.excerpt : link.title}</span>
                </li>
              ))}
          </ul>
        )}
      </aside>
    </div>
  );
}

export default NoteEditor;
