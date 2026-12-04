// SPDX-License-Identifier: AGPL-3.0-or-later
// "Last edited by Claude (agent) 2 minutes ago" under a note's title (R-3.6.84): the newest change
// history has for the note, its actor worded for its place in the sentence, an agent by its
// display name with its mark.
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { NotePath, VaultId } from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { useRevision } from "../AppState";
import { parseActor } from "../changes/describe";
import { formatAgo } from "../format";
import { useLoad } from "../useLoad";
import { AgentMark } from "./AgentMark";
import { agentKey, colorsByName, shownAgentName } from "./agents";
import { useAgents } from "./SharedAgents";
import { useNow } from "./useNow";

export function EditedBy({ vault, path }: { readonly vault: VaultId; readonly path: NotePath }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const { preference } = useDateFormat();
  const now = useNow();
  const agents = useAgents();
  const historyRev = useRevision("history");
  const last = useLoad(async () => (await core.history({ kind: "vault", vault }, { path, limit: 1 }))[0] ?? null, [core, vault, path, historyRev]);
  if (last.status !== "ready" || last.value === null) return null;
  const entry = last.value;
  const { kind, name } = parseActor(entry.actor);
  // An agent as this vault names it, else as the cards do (the app's shared list).
  const list = agents.status === "ready" ? agents.value : [];
  const identity = kind === "agent" ? (colorsByName(list.filter((a) => a.vault === vault)).get(agentKey(name)) ?? colorsByName(list).get(agentKey(name))) : undefined;
  const shown = kind === "agent" ? shownAgentName({ name: identity?.name ?? name, label: identity?.label ?? null }) : name;
  const actor = t("note.editedBy.actor", { kind, name: shown });
  return (
    <p className="note__edited">
      {kind === "agent" && <AgentMark name={shown} color={identity?.color ?? null} decorative />}
      <span>{t("note.editedBy", { actor, time: formatAgo(intl, entry.at, now, preference) })}</span>
    </p>
  );
}
