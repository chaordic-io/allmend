import type { Actor, ChangeEntry } from "../../core/types";
import { useT } from "../../i18n/useT";

/** An actor string split into its kind and name (`agent:Claude` → agent, Claude; R-3.4.27). */
export function parseActor(actor: Actor): { kind: string; name: string } {
  const colon = actor.indexOf(":");
  return colon === -1 ? { kind: actor, name: "" } : { kind: actor.slice(0, colon), name: actor.slice(colon + 1) };
}

/** Who made a change, as text (an agent and a device are named as such). */
export function actorText(t: ReturnType<typeof useT>, actor: Actor): string {
  const { kind, name } = parseActor(actor);
  switch (kind) {
    case "user":
      return name;
    case "device":
      return t("actor.device", { name });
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

/** Who made a change, in words (an agent and a device are named as such). */
export function ActorName({ actor }: { readonly actor: Actor }) {
  const t = useT();
  return <>{actorText(t, actor)}</>;
}

const OP_MESSAGES = {
  create: "change.noteCreated",
  modify: "change.noteEdited",
  delete: "change.noteDeleted",
  rename: "change.noteRenamed",
} as const;

/** What one change did, as a sentence in the UI's language (06 "Changes feed"). */
export function changeText(t: ReturnType<typeof useT>, entry: ChangeEntry): string {
  return t(OP_MESSAGES[entry.op], { path: entry.paths[0] ?? "" });
}

/** What one change did, worded per locale from the core's structure. */
export function ChangeText({ entry }: { readonly entry: ChangeEntry }) {
  const t = useT();
  return <>{changeText(t, entry)}</>;
}
