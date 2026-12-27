// SPDX-License-Identifier: AGPL-3.0-or-later
import { CLAIM_OFFLINE_FIELD, CLAIM_UNCONFIRMED_FIELD, type ClaimRefusal, type ConnectionsLock, type CoreError, type CoreErrorCode } from "../core/errors";
import type { MessageKey } from "../i18n/messages";
import { PRODUCT_NAME } from "../product";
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
    case "unconfirmable":
      return t("error.claimUnconfirmable");
  }
}

/**
 * R-3.6.77: why the record of connections can't be changed now, naming the file. A state, as the
 * standing notice in Settings → Agents says it; a refused action adds that nothing was changed.
 */
export function lockedReason(t: Translate, path: string, why: ConnectionsLock): string {
  return t(why === "unreadable" ? "error.connectionsUnreadable" : "error.connectionsNewer", { path, product: PRODUCT_NAME });
}

/**
 * What went wrong, in the user's words: a refusal the app words itself (R-3.10.3) says what it
 * is about; any other error says what its code means. `list` joins names as the locale does.
 */
export function errorReason(t: Translate, list: ListFormat, error: CoreError): string {
  const refusal = error.refusal;
  if (refusal?.kind === "linkTakenOver") {
    return t("error.linkTakenOver", { note: fileStem(refusal.note), link: refusal.link });
  }
  if (refusal?.kind === "duplicateBlockerId") {
    return t("error.duplicateBlockerId", { id: refusal.id });
  }
  if (refusal?.kind === "readOnly") return t("error.readOnly", { path: refusal.path });
  if (refusal?.kind === "connectionsLocked") return `${lockedReason(t, refusal.path, refusal.why)} ${t("error.nothingChanged")}`;
  if (refusal?.kind === "claimRefused") return claimReason(t, list, refusal.reason);
  if (refusal?.kind === "syncedVault") return t("error.syncedVault");
  if (refusal?.kind === "damagedMembersFile") return t("error.damagedMembersFile");
  // R-3.7.15 (product owner, 2026-12-26: "Refuse, explain"): No project for a subtask in its parent's project.
  if (refusal?.kind === "parentsProject") return t("error.parentsProject");
  // R-3.6.163: only a comment's author changes it; the app offers Edit and Delete only on its own.
  if (refusal?.kind === "notOwnComment") return t("error.notOwnComment");
  if (refusal?.kind === "invalidInput") return refusal.input === "" ? t("procedure.inputsRefused") : t("procedure.inputRefusedNamed", { input: refusal.input });
  // R-3.4.30: a claim or release the vault's sync server couldn't confirm; nothing was written.
  if (error.code === "unavailable" && error.field === CLAIM_OFFLINE_FIELD) return t("error.claimOffline");
  if (error.code === "unavailable" && error.field === CLAIM_UNCONFIRMED_FIELD) return t("error.claimNotConfirmed");
  return t(ERROR_MESSAGES[error.code]);
}
