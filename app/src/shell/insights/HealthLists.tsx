// SPDX-License-Identifier: AGPL-3.0-or-later
// Note health on the Insights page (R-3.6.128; insights §3.3, R-3.2.36): orphans, broken links,
// hubs and untouched notes, each a list paged by the core (`next`), "Show more" for the next page.
import { useId, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { HealthItem, HealthKind, HealthPage, VaultId } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { formatInstantDay } from "../format";
import { toCoreError, type CoreError } from "../../core/errors";
import { useLoad } from "../useLoad";
import { Choice } from "./Choice";

/** The lists, in the order shown. */
export const HEALTH_KINDS: readonly HealthKind[] = ["broken", "orphans", "hubs", "untouched"];

const TITLES: Readonly<Record<HealthKind, MessageKey>> = {
  broken: "health.broken",
  orphans: "health.orphans",
  hubs: "health.hubs",
  untouched: "health.untouched",
};

const HELP: Readonly<Record<HealthKind, MessageKey>> = {
  broken: "health.brokenHelp",
  orphans: "health.orphansHelp",
  hubs: "health.hubsHelp",
  untouched: "health.untouchedHelp",
};

/** The "untouched for" choices, in months (the core's default is 6, R-3.2.36). */
export const UNTOUCHED_MONTHS = [1, 3, 6, 12, 24] as const;

/** The pages after the first, kept for the first page they continue (a new first page starts over). */
interface More {
  readonly after: HealthPage;
  readonly items: readonly HealthItem[];
  readonly next: string | null;
}

function Item({ vault, item, kind }: { readonly vault: VaultId; readonly item: HealthItem; readonly kind: HealthKind }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const inVault = useInVault();
  const line = kind === "broken" ? item.link?.line : undefined;
  const href = formatHash({ section: "notes", path: item.path, ...(line === undefined ? {} : { line }), ...inVault(vault) });
  let detail: string;
  switch (kind) {
    case "broken":
      detail = t("health.brokenItem", { target: item.link?.target ?? "", line: item.link?.line ?? 0 });
      break;
    case "hubs":
      detail = t("health.linksIn", { count: item.backlinks ?? 0 });
      break;
    case "untouched":
      detail = item.last_change === null ? t("health.neverChanged") : t("health.lastChanged", { date: formatInstantDay(intl, item.last_change, dateFormat) });
      break;
    case "orphans":
      detail = item.path;
      break;
  }
  return (
    <li>
      <a href={href}>{item.title === "" ? item.path : item.title}</a>
      <span className="list__detail">{detail}</span>
    </li>
  );
}

function HealthList({ vault, kind, count }: { readonly vault: VaultId; readonly kind: HealthKind; readonly count: number | null }) {
  const t = useT();
  const core = useCore();
  const { revision } = useAppState();
  const headingId = useId();
  const [months, setMonths] = useState<number>(6);
  const ask = kind === "untouched" ? { kind, months } : { kind };
  const first = useLoad(() => core.noteHealth(vault, ask), [core, vault, kind, months, revision]);
  const [more, setMore] = useState<More | null>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<CoreError | null>(null);
  const page = first.status === "ready" ? first.value : null;
  const extra = more !== null && more.after === page ? more : null;
  const items = page === null ? [] : [...page.items, ...(extra?.items ?? [])];
  const next = extra === null ? (page?.next ?? null) : extra.next;
  const showMore = () => {
    if (page === null || next === null) return;
    setBusy(true);
    core.noteHealth(vault, { ...ask, cursor: next }).then(
      (answer) => {
        setMore({ after: page, items: [...(extra?.items ?? []), ...answer.items], next: answer.next });
        setFailed(null);
        setBusy(false);
      },
      (raw: unknown) => {
        setFailed(toCoreError(raw));
        setBusy(false);
      },
    );
  };
  return (
    <section className="health-list" aria-labelledby={headingId}>
      <h2 id={headingId} className="insights__heading">
        {count === null ? t(TITLES[kind]) : t("health.titleCount", { title: t(TITLES[kind]), count })}
      </h2>
      <p className="section__subtitle">{t(HELP[kind])}</p>
      {kind === "untouched" && (
        <Choice
          label={t("health.untouchedFor")}
          value={String(months)}
          options={UNTOUCHED_MONTHS.map((m) => ({ value: String(m), label: t("health.months", { months: m }) }))}
          onChange={(v) => {
            setMonths(Number(v));
          }}
        />
      )}
      {first.status === "loading" && <p className="section__status">{t("list.loading")}</p>}
      {first.status === "error" && <CoreErrorMessage error={first.error} />}
      {page !== null && items.length === 0 && <p className="detail__empty">{t("health.empty")}</p>}
      {items.length > 0 && (
        <ul className="mini-list health-list__items">
          {items.map((item) => (
            <Item key={`${item.path}:${String(item.link?.link ?? "")}`} vault={vault} item={item} kind={kind} />
          ))}
        </ul>
      )}
      {failed !== null && <CoreErrorMessage error={failed} />}
      {next !== null && (
        <button type="button" className="button" disabled={busy} onClick={showMore}>
          {t("health.showMore")}
        </button>
      )}
    </section>
  );
}

/** The four lists; `counts` the totals the notes stats give (broken links and orphans), null while unknown. */
export function HealthLists({ vault, counts }: { readonly vault: VaultId; readonly counts: { readonly broken: number; readonly orphans: number } | null }) {
  return (
    <div className="health-lists">
      {HEALTH_KINDS.map((kind) => (
        <HealthList key={kind} vault={vault} kind={kind} count={kind === "broken" || kind === "orphans" ? (counts?.[kind] ?? null) : null} />
      ))}
    </div>
  );
}
