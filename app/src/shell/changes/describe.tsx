// SPDX-License-Identifier: AGPL-3.0-or-later
import type { ActivityEvent, Actor, ChangeEntry, ChangeOp, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useSyncNames } from "../syncPeople";

/** An actor string split into its kind and name (`agent:Claude` → agent, Claude; R-3.4.27). */
export function parseActor(actor: Actor): { kind: string; name: string } {
  const colon = actor.indexOf(":");
  return colon === -1 ? { kind: actor, name: "" } : { kind: actor.slice(0, colon), name: actor.slice(colon + 1) };
}

/**
 * Who made a change, as text (an agent and a device are named as such). `named` is the name the
 * vault's sync server gives the actor (app-sync §3.7): a person's handle for `user:<id>`, a
 * device's name for `device:<id>`; without one, the id as recorded.
 */
export function actorText(t: ReturnType<typeof useT>, actor: Actor, named?: string): string {
  const { kind, name } = parseActor(actor);
  switch (kind) {
    case "user":
      return named ?? name;
    case "device":
      return t("actor.device", { name: named ?? name });
    case "agent":
      return t("actor.agent", { name });
    case "app":
      return t("actor.app");
    case "cli":
      return t("actor.cli");
    case "system":
      return t("actor.system");
    default:
      return t("actor.external");
  }
}

/** `actorText` with the names the vaults' servers give (app-sync §3.7): for the vault `vault`, or any open vault. */
export function useActorText(vault?: VaultId): (actor: Actor) => string {
  const t = useT();
  const names = useSyncNames();
  return (actor) => actorText(t, actor, names.nameOf(vault, actor));
}

/**
 * An actor split into its kind and the name a sentence gives it: a person (`user:<id>`) and a
 * device (`device:<id>`) as a vault's server names them (app-sync §3.7), else as recorded. Any
 * open vault's name serves, as a server's ids are its own and the same id never gets two names,
 * so one group of the Changes feed, which may span vaults, names its actor one way throughout.
 */
export function useNamedActor(): (actor: Actor) => { kind: string; name: string } {
  const names = useSyncNames();
  return (actor) => {
    const { kind, name } = parseActor(actor);
    return kind === "user" || kind === "device" ? { kind, name: names.nameOf(undefined, actor) ?? name } : { kind, name };
  };
}

/** Who made a change in `vault`, in words (an agent and a device are named as such; a person and a device as the vault's server names them). */
export function ActorName({ actor, vault }: { readonly actor: Actor; readonly vault?: VaultId | undefined }) {
  const text = useActorText(vault);
  return <>{text(actor)}</>;
}

const OP_MESSAGES = {
  create: "change.noteCreated",
  modify: "change.noteEdited",
  delete: "change.noteDeleted",
  rename: "change.noteRenamed",
} as const;

/** What a change did to the file at `path` (for a rename, its old path), as a sentence in the UI's language. */
export function opText(t: ReturnType<typeof useT>, op: ChangeOp, path: string): string {
  return t(OP_MESSAGES[op], { path });
}

/** What one change did, as a sentence in the UI's language (06 "Changes feed"). */
export function changeText(t: ReturnType<typeof useT>, entry: ChangeEntry): string {
  return opText(t, entry.op, entry.paths[0] ?? "");
}

/** What one change did, worded per locale from the core's structure. */
export function ChangeText({ entry }: { readonly entry: ChangeEntry }) {
  const t = useT();
  return <>{changeText(t, entry)}</>;
}

/** How a feed line names an assignee and a date: the caller knows the agents and the date format. */
export interface EventWords {
  /** An `@assign` handle as the feed shows it (an agent by its display name, R-3.3.88). */
  readonly who: (handle: string) => string;
  /** A `@due` value as written, in the locale's format (R-3.6.7). */
  readonly date: (value: string) => string;
}

/**
 * One event of a change's activity as a sentence in the UI's language (R-3.6.89). The task is
 * named by its title, else its id; a blocker by its title in the vault now, else its id; a new
 * blocker that is a person's decision reads "asked for a decision".
 */
export function eventText(t: ReturnType<typeof useT>, words: EventWords, event: ActivityEvent): string {
  const title = event.title !== "" ? event.title : (event.task ?? "…");
  const blocker = event.blocker_title ?? event.blocker ?? "…";
  const value = event.value;
  switch (event.kind) {
    case "created":
      return t("change.event.created", { title });
    case "removed":
      return t("change.event.removed", { title });
    case "completed":
      return t("change.event.completed", { title });
    case "reopened":
      return t("change.event.reopened", { title });
    case "cancelled":
      return t("change.event.cancelled", { title });
    case "status":
      return value === null ? t("change.event.statusCleared", { title }) : t("change.event.status", { title, status: value });
    case "assigned":
      return t("change.event.assigned", { title, who: words.who(value ?? "") });
    case "unassigned":
      return t("change.event.unassigned", { title, who: words.who(value ?? "") });
    case "blocker_added":
      return event.asks ? t("change.event.asked", { blocker }) : t("change.event.blockerAdded", { title, blocker });
    case "blocker_removed":
      return t("change.event.blockerRemoved", { title, blocker });
    case "due":
      return value === null ? t("change.event.dueRemoved", { title }) : t("change.event.due", { title, date: words.date(value) });
    case "outcome":
      return t("change.event.outcome", { title });
    case "context":
      return t("change.event.context", { title, count: event.context.length });
    case "edited":
      return t("change.event.edited", { title });
    case "claimed":
      return t("change.event.claimed", { title });
    case "released":
      return t("change.event.released", { title });
  }
}

/** The most event lines a change shows; the rest are counted (R-3.6.89; product owner, 2026-11-30). */
export const EVENT_LINES = 5;

/** A change's events as lines under its sentence, at most {@link EVENT_LINES}, then "and N more changes" (R-3.6.89). */
export function EventLines({ events, words }: { readonly events: readonly ActivityEvent[]; readonly words: EventWords }) {
  const t = useT();
  if (events.length === 0) return null;
  const shown = events.slice(0, EVENT_LINES);
  const rest = events.length - shown.length;
  return (
    <ul className="change__events">
      {shown.map((event, i) => (
        // Events have no id; their order within a change never changes.
        <li key={i} className={event.asks ? "change__event change__event--asks" : "change__event"}>
          {eventText(t, words, event)}
        </li>
      ))}
      {rest > 0 && <li className="change__event change__event--more">{t("change.event.more", { count: rest })}</li>}
    </ul>
  );
}
