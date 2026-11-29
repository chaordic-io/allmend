import type { ClaimRefusal, CoreError, CoreErrorCode } from "../core/errors";
import type { MessageKey } from "../i18n/messages";
import { fileStem } from "./notes/tree";
import { holderNames, type ListFormat } from "./tasks/claims";

export const ERROR_MESSAGES: Readonly<Record<CoreErrorCode, MessageKey>> = {
  unavailable: "error.unavailable",
  notFound: "error.notFound",
  conflict: "error.conflict",
  invalid: "error.invalid",
  io: "error.io",
  internal: "error.internal",
};

type Translate = (key: MessageKey, values?: Record<string, string | number>) => string;

/** R-3.6.70: why a claim was refused, one sentence each; holders and assignees named as the hold chip names them. */
function claimReason(t: Translate, list: ListFormat, refusal: ClaimRefusal): string {
  switch (refusal.reason) {
    case "held": {
      const { by } = refusal.hold;
      return by.length === 0 ? t("error.claimHeldSomeone") : t("error.claimHeld", { names: holderNames(t, list, by, false), count: by.length });
    }
    case "done":
      return t("error.claimDone");
    case "cancelled":
      return t("error.claimCancelled");
    case "blocked":
      return t("error.claimBlocked");
    case "has_status":
      return t("error.claimHasStatus", { status: refusal.status });
    case "not_assigned":
      return t("error.claimNotAssigned");
    case "assigned_to_others":
      return t("error.claimAssignedToOthers", { names: holderNames(t, list, refusal.assignees, false), count: refusal.assignees.length });
  }
}

/**
 * What went wrong, in the user's words: a refusal the app words itself (R-3.10.3) says what it
 * is about; any other error says what its code means. `list` joins names as the locale does.
 */
export function errorReason(t: Translate, list: ListFormat, error: CoreError): string {
  const refusal = error.refusal;
  if (refusal?.kind === "danglingLink") {
    return t("error.danglingLink", { note: fileStem(refusal.note), link: refusal.link });
  }
  if (refusal?.kind === "duplicateBlockerId") {
    return t("error.duplicateBlockerId", { id: refusal.id });
  }
  if (refusal?.kind === "claimRefused") return claimReason(t, list, refusal.reason);
  return t(ERROR_MESSAGES[error.code]);
}
