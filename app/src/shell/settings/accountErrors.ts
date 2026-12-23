// SPDX-License-Identifier: AGPL-3.0-or-later
// An account or sync command's refusal in the UI's words for its code (R-3.6.10): never the shell's
// English message, which is for its log.
import type { MessageKey } from "../../i18n/messages";
import type { AccountsErrorCode, AccountsFailure, CertificateProblem } from "../../platform/accounts";

const MESSAGES: Readonly<Record<AccountsErrorCode, MessageKey>> = {
  invalidAddress: "accounts.error.invalidAddress",
  plainHttp: "accounts.error.plainHttp",
  certificate: "accounts.error.certificate",
  unavailable: "accounts.error.unavailable",
  invalidCredentials: "accounts.error.invalidCredentials",
  signupClosed: "accounts.error.signupClosed",
  signedOut: "accounts.error.signedOut",
  notSignedIn: "accounts.error.notSignedIn",
  refused: "accounts.error.refused",
  io: "accounts.error.io",
  vaultIo: "accounts.error.vaultIo",
  internal: "accounts.error.internal",
  filesDiffer: "accounts.error.filesDiffer",
  accessLost: "accounts.error.accessLost",
  connected: "accounts.error.connected",
  notConnected: "accounts.error.notConnected",
  notEmpty: "accounts.error.notEmpty",
  notFound: "accounts.error.notFound",
  invalid: "accounts.error.invalid",
  agentSignIn: "accounts.error.agentSignIn",
};

/** What a refused certificate needs (R-3.4.33): the ones that can be accepted are asked about instead. */
const CERTIFICATE_MESSAGES: Readonly<Record<CertificateProblem["kind"], MessageKey>> = {
  selfSigned: "accounts.certificate.selfSigned",
  changed: "accounts.certificate.changed",
  expired: "accounts.certificate.expired",
  wrongName: "accounts.certificate.wrongName",
  unknownIssuer: "accounts.certificate.unknownIssuer",
  other: "accounts.certificate.other",
};

/** The message for `failure`: a certificate's by what is wrong with it, a refused field's by the field. */
export function accountsErrorKey(failure: AccountsFailure): MessageKey {
  if (failure.code === "certificate" && failure.certificate !== undefined) return CERTIFICATE_MESSAGES[failure.certificate.kind];
  if (failure.code === "refused") {
    if (failure.field === "email") return "accounts.error.refusedEmail";
    if (failure.field === "password") return "accounts.error.refusedPassword";
    if (failure.field === "deviceName") return "accounts.error.refusedDeviceName";
    // A quota of the server (R-3.8.21).
    if (failure.field === "quota") return "accounts.error.quota";
  }
  return MESSAGES[failure.code];
}
