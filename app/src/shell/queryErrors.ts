// SPDX-License-Identifier: AGPL-3.0-or-later
// The core's query parse errors carry a message key, `query.<kind>`
// (crates/vault-core/src/query/error.rs `ErrorKind::key`); the catalogues word them.
import type { QueryParseError } from "../core/types";
import type { MessageKey } from "../i18n/messages";

export const QUERY_ERROR_MESSAGES: Readonly<Record<string, MessageKey>> = {
  unterminated_quote: "query.unterminated_quote",
  unterminated_link: "query.unterminated_link",
  unclosed_paren: "query.unclosed_paren",
  unexpected_paren: "query.unexpected_paren",
  empty_group: "query.empty_group",
  missing_operand: "query.missing_operand",
  empty_phrase: "query.empty_phrase",
  mixed_quoting: "query.mixed_quoting",
  unknown_key: "query.unknown_key",
  missing_value: "query.missing_value",
  invalid_status: "query.invalid_status",
  invalid_date: "query.invalid_date",
  overdue_not_due: "query.overdue_not_due",
  invalid_priority: "query.invalid_priority",
  invalid_tag: "query.invalid_tag",
  invalid_field_name: "query.invalid_field_name",
  missing_operator: "query.missing_operator",
  ordering_on_text: "query.ordering_on_text",
  invalid_sort: "query.invalid_sort",
  invalid_group: "query.invalid_group",
  duplicate_parameter: "query.duplicate_parameter",
  parameter_not_on_own_line: "query.parameter_not_on_own_line",
  too_deep: "query.too_deep",
};

/** The message for a parse error; a kind this build doesn't know gets the general one. */
export function queryErrorMessage(error: QueryParseError): MessageKey {
  return QUERY_ERROR_MESSAGES[error.kind] ?? "query.invalid";
}
