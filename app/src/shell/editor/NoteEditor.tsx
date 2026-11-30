// The note editor (06 "Notes"): CodeMirror 6 with live preview from the core's spans, clickable
// checkboxes, `[[` autocomplete, a raw-source toggle, the backlinks panel, conflict cards, and
// external edits merged in without losing the cursor. Loaded lazily (review-context: performance).
import { EditedBy } from "../agents/EditedBy";
import { autocompletion, type CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { Annotation, Compartment, EditorSelection, EditorState } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { IntlProvider, useIntl } from "react-intl";
import type { CoreApi } from "../../core/api";
import { CoreProvider, useCore } from "../../core/CoreProvider";
import { CoreError, toCoreError } from "../../core/errors";
import type { ContentHash, LinkRef, NoteDocument, NotePath, TaskId, VaultId, VaultSummary } from "../../core/types";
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
import { CoreErrorMessage } from "../CoreErrorMessage";
import { ERROR_MESSAGES } from "../errors";
import { ToastBridge, useToast, type ToastMessage } from "../Toast";
import { useLoad } from "../useLoad";
import { TaskQueryView } from "../views/TaskSection";
import { chipLabel } from "./chips";
import { formatKeymap, freshModel, freshParse, requestParse, runFormat, setParse, type Parser } from "./editorFormat";
import { FormatToolbar } from "./FormatToolbar";
import { findInNote, findLabels, openFindFromPage } from "./findPanel";
import { formatState, PLAIN, type FormatState } from "./formatting";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { mountDiagram } from "./diagram";
import { linkOf, livePreview, setRaw, setSpecs } from "./livePreview";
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
import { linkContext } from "../linkContext";
import { OutcomeBridge, useAskOutcome, useCompleteOp } from "../tasks/Outcome";

/** Marks changes that came from the core, so they aren't saved back. */
const fromCore = Annotation.define<boolean>();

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
    // The widget's task index is in the parse it was drawn from, which may be stale: unused.
    toggleRef.current = (_task: number, lineNumber: number) => {
      const toggle = async () => {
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
        const completing = task.status === "open";
        // A task others wait on asks for an Outcome first (R-3.6.71); Cancel completes nothing.
        const op = completing ? await completeOp(ref, null) : { kind: "reopen" as const, task: ref };
        if (op === null) {
          applyIfUntouched(current, editsBefore);
          return;
        }
        const result = await core.applyOps(vault.id, [op]);
        bump();
        if (completing) completed(vault.id, result);
        // Typed on while the toggle ran: the editor keeps those keystrokes (E13).
        applyIfUntouched(await core.readNote(vault.id, path), editsBefore);
      };
      toggle().catch((raw: unknown) => {
        setSaveError(toCoreError(raw));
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
              formatKeymap(reparse),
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
              autocompletion({
                override: [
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
                        apply: `${hit.insert}]]`,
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
                drop: (event, editorView) => {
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

  // What printing the note prints (R-3.6.52): its text as it is now, unsaved edits included, as
  // the core parses it.
  const printable = useMemo<Printable | null>(
    () =>
      state === "ready"
        ? {
            prepare: async () => {
              const text = view.current?.state.doc.toString() ?? doc.current?.text ?? "";
              const parsed = await core.parseNote(path, text);
              return { title: parsed.title, vault: vault.name, body: <NotePrint vault={vault.id} path={path} text={text} parsed={parsed} remote={embedNote.current.remote} /> };
            },
          }
        : null,
    [state, core, path, vault.id, vault.name],
  );
  useRegisterPrintable(printable);
  const printItems = usePrintItems();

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
            <RowMenu label={t("print.noteMenu")} items={printItems} className="note__more" tabbable>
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
              runFormat(editor, parser.current, action);
              editor.focus();
            }}
          />
        )}
        <div ref={host} className="note__editor" />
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
