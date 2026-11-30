// What a note and a task list print as (R-3.6.52): a note as it reads in the normal view (from
// the core's parse, through the live preview's specs), a task list as shown (its status choice,
// groups, and each task's checkbox, title, due date, priority and project), each under a header
// with its name, vault and the print date. Static: no buttons, menus or hover actions.
import {
  createContext,
  use,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type {
  LinkState,
  NotePath,
  ParsedNote,
  TaskRow,
  VaultId,
  VaultScope,
} from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useList, useT } from "../../i18n/useT";
import {
  AttachmentEmbed,
  InPrint,
  type RemoteLoads,
} from "../attachments/Attachments";
import { highlightRuns, type CodeRun } from "../editor/codeHighlight";
import { chipLabel } from "../editor/chips";
import { mountDiagram } from "../editor/diagram";
import { buildSpecs } from "../editor/specs";
import { chipView, linkKey } from "../editor/linkChips";
import { ERROR_MESSAGES } from "../errors";
import { formatDue, formatPlainDate } from "../format";
import { queryErrorMessage } from "../queryErrors";
import { localDate } from "../tasks/dates";
import { groupHeading, groupKey, headingsFor } from "../tasks/groups";
import { taskTree } from "../tasks/tree";
import { useHeadingText } from "../tasks/headingText";
import { TitleText } from "../tasks/TitleText";
import { printLayout, type PrintBlock, type PrintPart } from "./layout";

/** The print's header: its name, the vault, and when it was printed, in the user's date format. */
export function PrintHeader({
  title,
  vault,
  subtitle,
}: {
  readonly title: string;
  readonly vault: string;
  readonly subtitle?: string;
}) {
  const t = useT();
  const intl = useIntl();
  const { preference } = useDateFormat();
  return (
    <header className="print-header">
      <h1 className="print-header__title">{title}</h1>
      <p className="print-header__meta">
        {[
          vault,
          ...(subtitle === undefined ? [] : [subtitle]),
          t("print.printed", {
            date: formatPlainDate(intl, localDate(new Date()), preference),
          }),
        ].join(" · ")}
      </p>
    </header>
  );
}

/** The checkbox's marks on paper. */
const BOX = { checked: "\u2611", open: "\u2610" } as const;

function Checkbox({ checked }: { readonly checked: boolean }) {
  const t = useT();
  return (
    <span
      className={`print-checkbox${checked ? " print-checkbox--checked" : ""}`}
      role="img"
      aria-label={t(checked ? "print.checked" : "print.unchecked")}
    >
      {checked ? BOX.checked : BOX.open}
    </span>
  );
}

function Diagram({ code }: { readonly code: string }) {
  const t = useT();
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (box.current === null) return;
    return mountDiagram(
      box.current,
      code,
      {
        image: t("diagram.image"),
        failed: t("diagram.failed"),
        elkUnavailable: t("diagram.elkUnavailable"),
      },
      "light",
    );
  }, [code, t]);
  return <div ref={box} className="cm-diagram" />;
}

function Code({
  code,
  language,
}: {
  readonly code: string;
  readonly language: string | null;
}) {
  const [runs, setRuns] = useState<readonly CodeRun[] | null | "loading">(
    "loading",
  );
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
    <div
      className={`cm-codeblock${runs === "loading" && language !== null ? " print-code--loading" : ""}`}
    >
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
function QueryTasks({
  query,
  vault,
}: {
  readonly query: string;
  readonly vault: VaultId;
}) {
  const core = useCore();
  const t = useT();
  const [shown, setShown] = useState<
    { readonly rows: readonly TaskRow[] } | { readonly failed: string } | null
  >(null);
  useEffect(() => {
    let alive = true;
    const scope: VaultScope = { kind: "vault", vault };
    core.queryTasks(scope, { kind: "query", text: query }).then(
      (result) => {
        if (!alive) return;
        if (result.ok) setShown({ rows: result.tasks ?? [] });
        else
          setShown({
            failed: t("query.failed", {
              reason: t(
                result.error === undefined
                  ? "query.invalid"
                  : queryErrorMessage(result.error),
              ),
            }),
          });
      },
      (raw: unknown) => {
        if (alive)
          setShown({ failed: t(ERROR_MESSAGES[toCoreError(raw).code]) });
      },
    );
    return () => {
      alive = false;
    };
  }, [core, query, vault, t]);
  if (shown === null) return <div className="print-query--loading" />;
  if ("failed" in shown)
    return <p className="print-list__failed">{shown.failed}</p>;
  return <TaskListPrint rows={shown.rows} />;
}

function Block({
  block,
  vault,
  path,
  remote,
}: {
  readonly block: PrintBlock;
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly remote: RemoteLoads | undefined;
}) {
  switch (block.kind) {
    case "diagram":
      return <Diagram code={block.code} />;
    case "code":
      return <Code code={block.code} language={block.language} />;
    case "query":
      return <QueryTasks query={block.query} vault={vault} />;
    case "table":
      return (
        <TablePrint block={block} vault={vault} path={path} remote={remote} />
      );
  }
}

/** A table as a grid (R-3.6.65); its header row repeats atop each printed page it runs onto. */
function TablePrint({
  block,
  vault,
  path,
  remote,
}: {
  readonly block: Extract<PrintBlock, { kind: "table" }>;
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly remote: RemoteLoads | undefined;
}) {
  const [head, ...body] = block.rows;
  const cell = (parts: readonly PrintPart[], c: number, header: boolean) => {
    const align = block.alignments[c] ?? "none";
    const content = parts.map((part, j) => (
      <Part key={j} part={part} vault={vault} path={path} remote={remote} />
    ));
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

/** The chips' states of the note printed (R-3.6.96): links print as their chips read. */
const PrintLinkStates = createContext<ReadonlyMap<string, LinkState>>(
  new Map(),
);

function Part({
  part,
  vault,
  path,
  remote,
}: {
  readonly part: PrintPart;
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly remote: RemoteLoads | undefined;
}) {
  const t = useT();
  const list = useList();
  const states = use(PrintLinkStates);
  const intl = useIntl();
  const { preference } = useDateFormat();
  switch (part.kind) {
    case "text":
      return part.classes.length === 0 ? (
        <>{part.text}</>
      ) : (
        <span className={part.classes.join(" ")}>{part.text}</span>
      );
    case "target":
      // The target in brackets after the link's text, as print shows a link's address.
      return (
        <span className="print-link-target">
          {["\u00a0(", part.target, ")"].join("")}
        </span>
      );
    case "checkbox":
      return <Checkbox checked={part.checked} />;
    case "chip":
      return (
        <span className="cm-chip">
          {chipLabel(part.token, intl, t, preference)}
        </span>
      );
    case "bullet":
      return <span className="cm-bullet" aria-hidden="true" />;
    case "embed":
      return (
        <AttachmentEmbed
          vault={vault}
          from={path}
          link={part.link}
          alt={part.alt}
          onOpenPdf={() => undefined}
          {...(remote === undefined ? {} : { remote })}
        />
      );
    case "link": {
      // As its chip reads (R-3.6.52, R-3.6.96): a task with its box, a web link with its address.
      const view = chipView(
        part,
        states.get(linkKey({ ...part.link, heading: part.heading })),
        t,
        list,
      );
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
            <span className="print-link-target">
              {["\u00a0(", part.link.target, ")"].join("")}
            </span>
          </span>
        );
      return <span className="print-link">{view.text}</span>;
    }
  }
}

/**
 * A note as it reads in the normal view (R-3.6.52), with the remote images the user loaded in its
 * editor (`remote`); one never loaded prints as its link. Its embeds draw at once (`InPrint`).
 */
export function NotePrint({
  vault,
  path,
  text,
  parsed,
  remote,
  linkStates,
}: {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly text: string;
  readonly parsed: ParsedNote;
  readonly remote?: RemoteLoads;
  /** The editor's chips' states, so links print as they read on screen (R-3.6.96). */
  readonly linkStates?: ReadonlyMap<string, LinkState>;
}) {
  const items = printLayout(text, buildSpecs(parsed, text));
  return (
    <PrintLinkStates value={linkStates ?? new Map()}>
      <InPrint.Provider value={true}>
        <div className="print-note cm-content">
          {items.map((item, i) =>
            item.kind === "block" ? (
              <Block
                key={i}
                block={item.block}
                vault={vault}
                path={path}
                remote={remote}
              />
            ) : (
              <div key={i} className={["cm-line", ...item.classes].join(" ")}>
                {item.parts.length === 0 ? (
                  <br />
                ) : (
                  item.parts.map((part, j) => (
                    <Part
                      key={j}
                      part={part}
                      vault={vault}
                      path={path}
                      remote={remote}
                    />
                  ))
                )}
              </div>
            ),
          )}
        </div>
      </InPrint.Provider>
    </PrintLinkStates>
  );
}

function TaskRows({ rows }: { readonly rows: readonly TaskRow[] }) {
  const t = useT();
  const intl = useIntl();
  const { preference } = useDateFormat();
  const today = localDate(new Date());
  // Nested as the list shows them (R-3.6.67), every parent unfolded on paper.
  const tree = taskTree(rows, {
    groupOf: (row) => groupKey(groupHeading(row, today)),
  });
  const shown = tree.map((place) => place.row);
  const headings = headingsFor(shown, today);
  const headingText = useHeadingText(today);
  const out: ReactNode[] = [];
  tree.forEach((place, i) => {
    const row = place.row;
    const heading = headings[i] ?? null;
    if (heading !== null)
      out.push(
        <li key={`h${String(i)}`} className="print-tasks__heading">
          {headingText(heading)}
        </li>,
      );
    const done = row.status !== "open";
    out.push(
      <li
        key={`r${String(i)}`}
        className={`print-task${done ? " print-task--done" : ""}${place.level > 1 ? " print-task--sub" : ""}`}
        style={
          place.level > 1
            ? ({
                "--task-level": String(place.level - 1),
              } as React.CSSProperties)
            : undefined
        }
      >
        <Checkbox checked={done} />
        <span className="print-task__title">
          <TitleText title={row.title} marks={row.title_marks} />
        </span>
        <span className="print-task__meta">
          {[
            // R-3.6.58: a cancelled task says so; an open one names its status (R-3.6.57).
            ...(row.status === "cancelled" ? [t("status.cancelled")] : []),
            ...(row.status === "open" && row.status_name !== null
              ? [row.status_name]
              : []),
            ...(row.due === null
              ? []
              : [formatDue(intl, row.due, row.due_time, preference)]),
            ...(row.priority === null
              ? []
              : [t("task.priority", { p: row.priority })]),
            ...(row.progress === null
              ? []
              : [
                  t("task.progress", {
                    done: row.progress.done,
                    total: row.progress.total,
                  }),
                ]),
            ...(place.breadcrumb === null
              ? []
              : [t("task.inParent", { title: place.breadcrumb })]),
            row.project === null
              ? t("task.from", { note: row.note_title })
              : row.project.title,
          ].join(" · ")}
        </span>
      </li>,
    );
  });
  return <ul className="print-tasks">{out}</ul>;
}

/**
 * A task list as shown (R-3.6.52): the vaults its query failed in (R-3.6.31), then its groups and
 * tasks, or "No tasks." (its status choice is in the header).
 */
export function TaskListPrint({
  rows,
  notices = [],
}: {
  readonly rows: readonly TaskRow[];
  readonly notices?: readonly string[];
}) {
  const t = useT();
  return (
    <div className="print-list">
      {notices.map((notice) => (
        <p key={notice} className="print-list__failed">
          {notice}
        </p>
      ))}
      {rows.length === 0 ? (
        <p className="print-list__empty">{t("print.noTasks")}</p>
      ) : (
        <TaskRows rows={rows} />
      )}
    </div>
  );
}
