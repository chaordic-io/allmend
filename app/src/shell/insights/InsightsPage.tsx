// The Insights page (R-3.6.127 to R-3.6.130; docs/proposals/insights.md §3.6): the vault's link
// graph, its notes' health, its task stats and what people and agents did. Every number is the
// core's (R-3.10.47), each answer bounded; nothing here walks the files.
import { useId, useMemo, useState, type SyntheticEvent } from "react";
import { useCore } from "../../core/CoreProvider";
import type { Stats, Subgraph, VaultId } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { formatHash, INSIGHTS_TABS, type InsightsTab } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { go } from "../go";
import { useLoad, type Load } from "../useLoad";
import { GraphCanvas } from "./GraphCanvas";
import { byProminence } from "./graphModel";
import { Choice } from "./Choice";
import { HealthLists } from "./HealthLists";
import { useNodeName } from "./LocalGraph";
import { StatsResult, useActorName } from "./StatsParts";

/** Above this many notes the overview comes clustered by folder (R-3.2.37; insights §Q3 (a)). */
export const OVERVIEW_MAX_NODES = 2_000;
/** The text alternative lists this many of the graph's nodes at a time. */
export const LIST_PAGE = 100;
/** The stats windows offered, in days (the core's default is 28). */
export const WINDOWS = [7, 28, 90, 365] as const;

const TAB_LABELS: Readonly<Record<InsightsTab, MessageKey>> = {
  graph: "insights.graph",
  notes: "insights.notes",
  tasks: "insights.tasks",
  people: "insights.people",
};

function WindowSelect({ days, onDays }: { readonly days: number; readonly onDays: (days: number) => void }) {
  const t = useT();
  return (
    <Choice
      label={t("stats.window")}
      value={String(days)}
      options={WINDOWS.map((d) => ({ value: String(d), label: t("stats.lastDays", { days: d }) }))}
      onChange={(v) => {
        onDays(Number(v));
      }}
    />
  );
}

/** Stats as they load: a line while loading, the error, or the numbers. */
function StatsLoaded({ vault, stats, revision, actor = null }: { readonly vault: VaultId; readonly stats: Load<Stats>; readonly revision: number; readonly actor?: string | null }) {
  const t = useT();
  if (stats.status === "loading") return <p className="section__status">{t("list.loading")}</p>;
  if (stats.status === "error") return <CoreErrorMessage error={stats.error} />;
  return <StatsResult vault={vault} revision={revision} stats={stats.value} actor={actor} />;
}

/** The global graph (R-3.6.127): an overview of a folder (and tag), clusters expanded by opening them. */
function GraphTab({ vault }: { readonly vault: VaultId }) {
  const t = useT();
  const core = useCore();
  const { revision } = useAppState();
  const inVault = useInVault();
  const nameOf = useNodeName();
  const [folder, setFolder] = useState("");
  const [tag, setTag] = useState("");
  const [typed, setTyped] = useState("");
  const [shown, setShown] = useState(LIST_PAGE);
  const graph = useLoad(
    () => core.graph(vault, { filter: { folder: folder === "" ? null : folder, tag: tag === "" ? null : tag }, max_nodes: OVERVIEW_MAX_NODES }),
    [core, vault, folder, tag, revision],
  );
  const openFolder = (next: string) => {
    setFolder(next);
    setShown(LIST_PAGE);
  };
  const open = (g: Subgraph, i: number) => {
    const node = g.nodes[i];
    if (node === undefined) return;
    if (node.kind === "cluster") openFolder(node.path);
    else go(formatHash({ section: "notes", path: node.path, ...inVault(vault) }));
  };
  const parts = folder === "" ? [] : folder.split("/");
  const onTag = (event: SyntheticEvent) => {
    event.preventDefault();
    setTag(typed.trim().replace(/^#/, ""));
    setShown(LIST_PAGE);
  };
  return (
    <>
      <div className="insights__filters">
        <nav className="insights__crumbs" aria-label={t("graph.folders")}>
          <ol>
            <li>
              {parts.length === 0 ? (
                <span aria-current="location">{t("graph.allNotes")}</span>
              ) : (
                <button
                  type="button"
                  className="link-button"
                  onClick={() => {
                    openFolder("");
                  }}
                >
                  {t("graph.allNotes")}
                </button>
              )}
            </li>
            {parts.map((part, i) => (
              <li key={parts.slice(0, i + 1).join("/")}>
                {i === parts.length - 1 ? (
                  <span aria-current="location">{part}</span>
                ) : (
                  <button
                    type="button"
                    className="link-button"
                    onClick={() => {
                      openFolder(parts.slice(0, i + 1).join("/"));
                    }}
                  >
                    {part}
                  </button>
                )}
              </li>
            ))}
          </ol>
        </nav>
        <form className="insights__field" role="search" onSubmit={onTag}>
          <label>
            <span>{t("graph.tag")}</span>
            <input
              type="search"
              value={typed}
              placeholder={t("graph.tagPlaceholder")}
              onChange={(event) => {
                setTyped(event.currentTarget.value);
              }}
            />
          </label>
          <button type="submit" className="button button--small">
            {t("graph.apply")}
          </button>
        </form>
      </div>
      {graph.status === "loading" && <p className="section__status">{t("list.loading")}</p>}
      {graph.status === "error" && <CoreErrorMessage error={graph.error} />}
      {graph.status === "ready" && graph.value.nodes.length === 0 && <p className="detail__empty">{t("graph.overviewEmpty")}</p>}
      {graph.status === "ready" && graph.value.nodes.length > 0 && (
        <GraphOverview
          graph={graph.value}
          seed={`${vault}|${folder}|${tag}`}
          shown={shown}
          onMore={() => {
            setShown((n) => n + LIST_PAGE);
          }}
          nameOf={(i) => nameOf(graph.value, i)}
          onOpen={(i) => {
            open(graph.value, i);
          }}
          hrefOf={(path) => formatHash({ section: "notes", path, ...inVault(vault) })}
        />
      )}
    </>
  );
}

function GraphOverview({
  graph,
  seed,
  shown,
  onMore,
  nameOf,
  onOpen,
  hrefOf,
}: {
  readonly graph: Subgraph;
  readonly seed: string;
  readonly shown: number;
  readonly onMore: () => void;
  readonly nameOf: (i: number) => string;
  readonly onOpen: (i: number) => void;
  readonly hrefOf: (path: string) => string;
}) {
  const t = useT();
  const clusters = graph.nodes.filter((n) => n.kind === "cluster").length;
  const notes = graph.nodes.length - clusters;
  const summary = t("graph.overviewSummary", { matched: graph.matched, notes, clusters });
  // The text alternative: clusters first, then the most linked notes (the drawing's labels' order).
  const order = useMemo(() => byProminence(graph), [graph]);
  return (
    <>
      <p className="section__status">
        {[summary, graph.clustered ? t("graph.clustered", { limit: OVERVIEW_MAX_NODES }) : "", graph.truncated ? t("graph.truncated", { shown: notes, matched: graph.matched }) : ""].filter((s) => s !== "").join(" ")}
      </p>
      <GraphCanvas graph={graph} seed={seed} label={t("graph.overviewLabel", { summary })} nameOf={nameOf} onOpen={onOpen} />
      <details className="insights__list">
        <summary>{t("graph.asList")}</summary>
        <ul className="mini-list">
          {order.slice(0, shown).map((i) => {
            const node = graph.nodes[i];
            if (node === undefined) return null;
            return (
              <li key={`${node.kind}:${node.path}`}>
                {node.kind === "cluster" ? (
                  <button
                    type="button"
                    className="link-button"
                    onClick={() => {
                      onOpen(i);
                    }}
                  >
                    {nameOf(i)}
                  </button>
                ) : (
                  <a href={hrefOf(node.path)}>{node.title}</a>
                )}
                <span className="list__detail">{node.kind === "cluster" ? t("graph.openFolder") : t("health.linksIn", { count: node.backlinks })}</span>
              </li>
            );
          })}
        </ul>
        {order.length > shown && (
          <button type="button" className="button" onClick={onMore}>
            {t("health.showMore")}
          </button>
        )}
      </details>
    </>
  );
}

/** The notes' numbers and their health lists (R-3.6.128). */
function NotesTab({ vault }: { readonly vault: VaultId }) {
  const core = useCore();
  const { revision } = useAppState();
  const stats = useLoad(() => core.stats(vault, { kind: "notes" }), [core, vault, revision]);
  const notes = stats.status === "ready" && stats.value.kind === "notes" ? stats.value : null;
  return (
    <>
      <StatsLoaded vault={vault} stats={stats} revision={revision} />
      <HealthLists vault={vault} counts={notes} />
    </>
  );
}

/** Task stats over a window, for the vault or one project (R-3.6.129). */
function TasksTab({ vault }: { readonly vault: VaultId }) {
  const t = useT();
  const core = useCore();
  const { revision } = useAppState();
  const [days, setDays] = useState(28);
  const [chosen, setProject] = useState("");
  const projects = useLoad(() => core.listProjects({ kind: "vault", vault }), [core, vault, revision]);
  const options = projects.status === "ready" ? projects.value.filter((p) => p.vault === vault) : [];
  // A chosen project that is gone (its folder deleted, here or by sync) is all projects again,
  // as the field then shows, so its stats never stay on "not found".
  const project = projects.status === "ready" && !options.some((p) => p.key === chosen) ? "" : chosen;
  const stats = useLoad(() => core.stats(vault, { kind: "tasks", days, project: project === "" ? null : project }), [core, vault, days, project, revision]);
  return (
    <>
      <div className="insights__filters">
        <WindowSelect days={days} onDays={setDays} />
        <Choice
          label={t("stats.project")}
          value={project}
          options={[{ value: "", label: t("stats.allProjects") }, ...options.map((p) => ({ value: p.key, label: p.title }))]}
          onChange={setProject}
        />
      </div>
      <StatsLoaded vault={vault} stats={stats} revision={revision} />
    </>
  );
}

/** What each person and agent did over a window (R-3.6.130), from history's daily buckets. */
function PeopleTab({ vault }: { readonly vault: VaultId }) {
  const t = useT();
  const core = useCore();
  const { revision } = useAppState();
  const nameOf = useActorName(vault, revision);
  const [days, setDays] = useState(28);
  const [actor, setActor] = useState("");
  const stats = useLoad(() => core.stats(vault, { kind: "actors", days }), [core, vault, days, revision]);
  const actors = stats.status === "ready" && stats.value.kind === "actors" ? stats.value.actors : [];
  return (
    <>
      <div className="insights__filters">
        <WindowSelect days={days} onDays={setDays} />
        <Choice label={t("stats.actor")} value={actor} options={[{ value: "", label: t("stats.everyone") }, ...actors.map((a) => ({ value: a.actor, label: nameOf(a.actor) }))]} onChange={setActor} />
      </div>
      <StatsLoaded vault={vault} stats={stats} revision={revision} actor={actors.some((a) => a.actor === actor) ? actor : null} />
    </>
  );
}

export function InsightsPage({ tab }: { readonly tab: InsightsTab }) {
  const t = useT();
  const { vault, vaults } = useAppState();
  const vaultFieldId = useId();
  const [chosen, setChosen] = useState<string | null>(null);
  const open = vaults ?? [];
  const current = open.find((v) => v.id === chosen) ?? vault;
  if (current === null) return null;
  return (
    <div className="insights">
      {open.length > 1 && (
        <div className="insights__field">
          <label htmlFor={vaultFieldId}>{t("insights.vault")}</label>
          <select
            id={vaultFieldId}
            value={current.id}
            onChange={(event) => {
              setChosen(event.currentTarget.value);
            }}
          >
            {open.map((v) => (
              <option key={v.id} value={v.id}>
                {v.name}
              </option>
            ))}
          </select>
        </div>
      )}
      <nav className="tabs" aria-label={t("insights.tabs")}>
        {INSIGHTS_TABS.map((option) => (
          <a key={option} className="tabs__tab" href={formatHash({ section: "insights", tab: option })} aria-current={tab === option ? "page" : undefined}>
            {t(TAB_LABELS[option])}
          </a>
        ))}
      </nav>
      {/* Each vault's page is its own: a filter chosen in one isn't carried to another. */}
      {tab === "graph" && <GraphTab key={current.id} vault={current.id} />}
      {tab === "notes" && <NotesTab key={current.id} vault={current.id} />}
      {tab === "tasks" && <TasksTab key={current.id} vault={current.id} />}
      {tab === "people" && <PeopleTab key={current.id} vault={current.id} />}
    </div>
  );
}

export default InsightsPage;
