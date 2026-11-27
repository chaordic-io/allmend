import type { CoreErrorCode } from "../core/errors";
import type { MessageKey } from "../i18n/messages";

export const ERROR_MESSAGES: Readonly<Record<CoreErrorCode, MessageKey>> = {
  unavailable: "error.unavailable",
  notFound: "error.notFound",
  conflict: "error.conflict",
  invalid: "error.invalid",
  io: "error.io",
  internal: "error.internal",
};
