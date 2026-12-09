// SPDX-License-Identifier: AGPL-3.0-or-later
// The local graph panel beside a note (R-3.6.125; insights §3.2): the note, the notes it links to
// and that link to it (two links away on request), and its tasks as small nodes; drawn as SVG
// with the layout in a worker, and listed as text (its text alternative, WCAG 1.1.1).
import { useId, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { NotePath, Subgraph, VaultId } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useAppState, useInVault, useScopedRevision } from "../AppState";
import { isTemplateNote } from "../notes/templates";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { useLoad } from "../useLoad";
import { useInView } from "../attachments/Attachments";
import { nodeKey, relationsOf, type Relation } from "./graphModel";
import { GraphSvg } from "./GraphSvg";

/** The most nodes the local graph asks for (the size the renderer decision measured it at). */
export const LOCAL_GRAPH_MAX_NODES = 300;

const RELATIONS: Readonly<Record<Relation, MessageKey>> = {
  in: "graph.relationIn",
  out: "graph.relationOut",
  both: "graph.relationBoth",
  task: "graph.relationTask",
  far: "graph.relationFar",
};

/** A node's accessible name: a note by its title and links in, a task by its title and whether it is done. */
export function useNodeName(): (graph: Subgraph, index: number) => string {
  const t = useT();
  return (graph, index) => {
    const node = graph.nodes[index];
    if (node === undefined) return "";
    switch (node.kind) {
      case "task":
        return t(node.status === "done" ? "graph.nodeTaskDone" : "graph.nodeTask", { title: node.title });
      case "cluster":
        return t("graph.nodeCluster", { folder: node.path, notes: node.notes });
      case "note":
        return t("graph.nodeNote", { title: node.title, backlinks: node.backlinks });
    }
  };
}

export function LocalGraph({ vault, path, title }: { readonly vault: VaultId; readonly path: NotePath; readonly title: string }) {
  const t = useT();
  const core = useCore();
  const inVault = useInVault();
  const headingId = useId();
  const nameOf = useNodeName();
  const [far, setFar] = useState(false);
  // R-3.6.154: asked for, laid out and drawn only while the panel is in view (it sits below the
  // note's text), not with every note opened; a change of the notes or files while it is out of
  // view is asked for when it comes back (R-3.6.125; step 12k, the owner's question 6 taken as
  // recommended, assumed 2026-12-04, not confirmed). `seen` is the revision last asked for.
  const [onScreen, setOnScreen] = useState(false);
  const panel = useInView(setOnScreen, "0px");
  const linksRev = useScopedRevision({ kind: "vault", vault }, "notes", "files");
  const [seen, setSeen] = useState<string | null>(null);
  if (onScreen && seen !== linksRev) setSeen(linksRev);
  // A template is no part of the link graph (R-3.2.36): its panel says so, and asks for nothing.
  const summary = useAppState().vaults?.find((v) => v.id === vault);
  const template = summary !== undefined && isTemplateNote(summary, path);
  const graph = useLoad(
    () => (seen !== null && !template ? core.graph(vault, { centre: path, depth: far ? 2 : 1, max_nodes: LOCAL_GRAPH_MAX_NODES, tasks: true }) : new Promise<Subgraph>(() => undefined)),
    [core, vault, path, far, seen, template],
  );
  const hrefOf = (g: Subgraph) => (i: number) => formatHash({ section: "notes", path: g.nodes[i]?.path ?? path, ...inVault(vault) });

  let body;
  if (template) body = <p className="detail__empty">{t("graph.localTemplate")}</p>;
  else if (graph.status === "loading") body = <p className="section__status">{t("list.loading")}</p>;
  // A note not in the index yet (just made) has no links: nothing to draw.
  else if (graph.status === "error") body = graph.error.code === "notFound" ? <p className="detail__empty">{t("graph.localEmpty")}</p> : <CoreErrorMessage error={graph.error} />;
  else if (graph.value.nodes.length <= 1) body = <p className="detail__empty">{t("graph.localEmpty")}</p>;
  else {
    const g = graph.value;
    const relations = relationsOf(g);
    const notes = g.nodes.filter((n, i) => i > 0 && n.kind === "note").length;
    const tasks = g.nodes.filter((n) => n.kind === "task").length;
    body = (
      <>
        <GraphSvg
          graph={g}
          seed={`${vault}|${path}`}
          label={t("graph.localLabel", { title })}
          hrefOf={hrefOf(g)}
          nameOf={(i) => nameOf(g, i)}
          atOnce
        />
        <p className="local-graph__summary">
          {g.truncated ? [t("graph.localSummary", { notes, tasks }), t("graph.truncated", { shown: g.nodes.length, matched: g.matched })].join(" ") : t("graph.localSummary", { notes, tasks })}
        </p>
        <details className="local-graph__list">
          <summary>{t("graph.asList")}</summary>
          <ul className="mini-list">
            {g.nodes.map((node, i) =>
              i === 0 ? null : (
                <li key={nodeKey(node)}>
                  <a href={hrefOf(g)(i)}>{node.title}</a>
                  <span className="list__detail">{t(RELATIONS[relations[i] ?? "far"], { depth: node.depth })}</span>
                </li>
              ),
            )}
          </ul>
        </details>
      </>
    );
  }
  return (
    <aside ref={panel} className="local-graph" aria-labelledby={headingId}>
      <div className="local-graph__header">
        <h2 id={headingId} className="note__side-title">
          {t("graph.local")}
        </h2>
        <button
          type="button"
          className="button button--small"
          aria-pressed={far}
          onClick={() => {
            setFar((on) => !on);
          }}
        >
          {t("graph.twoLinks")}
        </button>
      </div>
      {body}
    </aside>
  );
}
