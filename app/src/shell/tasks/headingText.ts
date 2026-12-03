// SPDX-License-Identifier: AGPL-3.0-or-later
// A task group heading's text (R-3.6.30), for the list on screen and its print (R-3.6.52).
import { useIntl } from "react-intl";
import type { PlainDate } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatDayHeading } from "../format";
import { addDays } from "./dates";
import type { GroupHeading } from "./groups";

/** The heading's text: a day as the list words it, a project by its title. */
export function useHeadingText(today: PlainDate): (heading: GroupHeading) => string {
  const t = useT();
  const intl = useIntl();
  return (h) => {
    switch (h.kind) {
      case "overdue":
        return t("tasks.group.overdue");
      case "today":
        return t("tasks.group.today");
      case "tomorrow":
        return t("tasks.group.tomorrow");
      case "day":
        return formatDayHeading(intl, h.date);
      case "noDate":
        return t("tasks.group.noDate");
      case "project":
        return h.title;
      case "noProject":
        return t("tasks.group.noProject");
      case "noStatus":
        return t("tasks.group.noStatus");
      case "status":
        return h.name;
      case "done":
        return t("tasks.group.done");
      case "cancelled":
        return t("tasks.group.cancelled");
      case "completed":
        if (h.date === null) return t("tasks.group.noDate");
        if (h.date === today) return t("tasks.group.today");
        return h.date === addDays(today, -1) ? t("tasks.group.yesterday") : formatDayHeading(intl, h.date);
    }
  };
}
