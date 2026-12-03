// SPDX-License-Identifier: AGPL-3.0-or-later
import type { ReactNode } from "react";
import type { Load } from "../useLoad";
import { useT } from "../../i18n/useT";
import { EmptyState } from "../EmptyState";
import { CoreErrorMessage } from "../CoreErrorMessage";

export interface LinkItem {
  readonly key: string;
  readonly href: string;
  readonly title: string;
  readonly detail?: string;
  /** A control at the row's end (a project's status menu on the Projects page, R-3.6.60). */
  readonly action?: ReactNode;
  /** The heading the item is listed under (its vault's name when several are open, 06). */
  readonly group?: { readonly key: string; readonly name: string };
}

function Rows({ items }: { readonly items: readonly LinkItem[] }) {
  return (
    <ul className="list">
      {items.map((item) => (
        <li key={item.key} className={item.action === undefined ? "list__row" : "list__row list__row--actions"}>
          <a className="list__title" href={item.href}>
            {item.title}
          </a>
          {item.detail !== undefined && <span className="list__detail">{item.detail}</span>}
          {item.action}
        </li>
      ))}
    </ul>
  );
}

/** A list of places (projects, notes, views), or its empty state. */
export function LinkList({ load, emptyTitle, emptyBody }: { readonly load: Load<readonly LinkItem[]>; readonly emptyTitle: string; readonly emptyBody: string }) {
  const t = useT();
  if (load.status === "loading") return <p className="section__status" role="status">{t("list.loading")}</p>;
  if (load.status === "error")
    return (
      <CoreErrorMessage error={load.error} />
    );
  if (load.value.length === 0) return <EmptyState title={emptyTitle} body={emptyBody} />;
  if (load.value.every((item) => item.group === undefined)) return <Rows items={load.value} />;
  // Grouped, in the order the groups first appear.
  const groups = new Map<string, { name: string; items: LinkItem[] }>();
  for (const item of load.value) {
    const group = item.group ?? { key: "", name: "" };
    const entry = groups.get(group.key) ?? { name: group.name, items: [] };
    entry.items.push(item);
    groups.set(group.key, entry);
  }
  return (
    <>
      {[...groups].map(([key, { name, items }]) => (
        <section key={key} className="list__group" aria-label={name}>
          <h3 className="list__group-title">{name}</h3>
          <Rows items={items} />
        </section>
      ))}
    </>
  );
}
