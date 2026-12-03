// SPDX-License-Identifier: AGPL-3.0-or-later
// The order the date field reads a typed date in (R-3.6.7): the date format's, or with "Follow
// language" the order the UI locale's capture grammar reads numeric dates in, asked of the core
// (R-3.7.12) so the field and quick capture read `03/04` alike from one source, never from a table
// of the UI's own.
import { useEffect, useState } from "react";
import { useIntl } from "react-intl";
import type { CoreApi } from "../../core/api";
import { useCore } from "../../core/CoreProvider";
import type { DateOrder } from "../../core/types";
import { typedDateOrder } from "../../i18n/dateFormat";
import { useDateFormat } from "../../i18n/I18nProvider";
import { captureGrammarFor } from "../../i18n/locales";

// Each core's answers by grammar: the order is fixed data, so it is asked once per grammar.
const known = new WeakMap<CoreApi, Map<string, DateOrder>>();

function knownOrder(core: CoreApi, grammar: string): DateOrder | null {
  return known.get(core)?.get(grammar) ?? null;
}

/**
 * The order a date typed in the field is read in; null only until the core has answered (a
 * moment, once per grammar), during which only ISO dates are read. Should the core fail, the
 * failure is reported by the core wrapper and the field keeps reading ISO and fixed formats.
 */
export function useTypedDateOrder(): DateOrder | null {
  const core = useCore();
  const intl = useIntl();
  const { preference } = useDateFormat();
  const grammar = captureGrammarFor(intl.locale);
  const [answered, setAnswered] = useState<{ readonly grammar: string; readonly order: DateOrder } | null>(null);
  const cached = knownOrder(core, grammar);
  useEffect(() => {
    if (knownOrder(core, grammar) !== null) return;
    let current = true;
    core.captureDateOrder(grammar).then(
      (order) => {
        const byGrammar = known.get(core) ?? new Map<string, DateOrder>();
        byGrammar.set(grammar, order);
        known.set(core, byGrammar);
        if (current) setAnswered({ grammar, order });
      },
      () => {
        // Kept unknown: ISO and the fixed formats still read (see above).
      },
    );
    return () => {
      current = false;
    };
  }, [core, grammar]);
  const order = cached ?? (answered?.grammar === grammar ? answered.order : null);
  return typedDateOrder(preference, order);
}
