// SPDX-License-Identifier: AGPL-3.0-or-later
// A ```` ```stats ```` block in a note (R-3.6.131; R-3.1.85): drawn read-only, as a query block is,
// with the core's reading of the block (its request, or the line it couldn't read) and the
// core's numbers; the same parts as the Insights page.
import { useCore } from "../../core/CoreProvider";
import type { StatsBlock, StatsBlockError, StatsKind, StatsRequest, VaultId } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { useLoad } from "../useLoad";
import { StatsResult, useActorName } from "./StatsParts";

const ERRORS: Readonly<Record<StatsBlockError["code"], MessageKey>> = {
  unknown_key: "statsBlock.unknownKey",
  bad_value: "statsBlock.badValue",
  repeated: "statsBlock.repeated",
  not_for_kind: "statsBlock.notForKind",
};

const KINDS: Readonly<Record<StatsKind, MessageKey>> = {
  notes: "insights.notes",
  tasks: "insights.tasks",
  actors: "insights.people",
  // No `stats` block asks for the agents' track record (R-3.10.48); named for completeness.
  agents: "scorecard.heading",
};

function Result({ vault, request, revision }: { readonly vault: VaultId; readonly request: StatsRequest; readonly revision: number }) {
  const t = useT();
  const core = useCore();
  const nameOf = useActorName(vault, revision);
  const stats = useLoad(() => core.stats(vault, request), [core, vault, request, revision]);
  const title =
    request.project !== null && request.project !== undefined
      ? t("statsBlock.project", { kind: t(KINDS[request.kind]), project: request.project })
      : request.actor !== null && request.actor !== undefined
        ? t("statsBlock.actor", { kind: t(KINDS[request.kind]), actor: nameOf(request.actor) })
        : t(KINDS[request.kind]);
  return (
    <section className="stats-block" aria-label={title}>
      <p className="stats-block__title" aria-hidden="true">
        {title}
      </p>
      {/* `--loading`: printing waits for the numbers (print/printing.ts). */}
      {stats.status === "loading" && <p className="section__status stats-block--loading">{t("list.loading")}</p>}
      {stats.status === "error" && <CoreErrorMessage error={stats.error} />}
      {stats.status === "ready" && <StatsResult vault={vault} revision={revision} stats={stats.value} actor={request.actor ?? null} />}
    </section>
  );
}

export function StatsBlockView({ vault, block, revision }: { readonly vault: VaultId; readonly block: StatsBlock; readonly revision: number }) {
  const t = useT();
  if (block.request === null) {
    const error = block.error;
    return (
      <p className="stats-block stats-block__error" role="note">
        {error === null ? t("statsBlock.badValue", { key: "", line: block.line }) : t(ERRORS[error.code], { key: error.key, line: error.line })}
      </p>
    );
  }
  return <Result vault={vault} request={block.request} revision={revision} />;
}
