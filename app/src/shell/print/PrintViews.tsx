// SPDX-License-Identifier: AGPL-3.0-or-later
// What a note and a task list print as (R-3.6.52): a note as it reads in the normal view (the
// read-only renderer embeds share, ./ReadOnlyNote.tsx), a task list as shown
// (./TaskListPrint.tsx), each under a header with its name, vault and the print date. Static: no
// buttons, menus or hover actions.
import { useIntl } from "react-intl";
import type { LinkState, NotePath, ParsedNote, VaultId } from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import type { RemoteLoads } from "../attachments/Attachments";
import { formatPlainDate } from "../format";
import { localDate } from "../tasks/dates";
import { ReadOnlyEnvProvider, ReadOnlyNote, type ReadOnlyEnv } from "./ReadOnlyNote";

export { TaskListPrint } from "./TaskListPrint";

/** The print's header: its name, the vault, and when it was printed, in the user's date format. */
export function PrintHeader({
  title,
  vault,
  subtitle,
}: {
  readonly title: string;
  readonly vault: string;
  readonly subtitle?: string;
}) {
  const t = useT();
  const intl = useIntl();
  const { preference } = useDateFormat();
  return (
    <header className="print-header">
      <h1 className="print-header__title">{title}</h1>
      <p className="print-header__meta">
        {[
          vault,
          ...(subtitle === undefined ? [] : [subtitle]),
          t("print.printed", {
            date: formatPlainDate(intl, localDate(new Date()), preference),
          }),
        ].join(" · ")}
      </p>
    </header>
  );
}

/** Nothing on paper opens: print has no buttons or links to follow. */
const nothing = () => undefined;

/**
 * A note as it reads in the normal view (R-3.6.52), with the remote images the user loaded in its
 * editor (`remote`); one never loaded prints as its link. Its embeds draw at once (`InPrint`);
 * its note embeds are asked for and waited for, as images are (R-3.6.106).
 */
export function NotePrint({
  vault,
  path,
  text,
  parsed,
  remote,
  linkStates,
}: {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly text: string;
  readonly parsed: ParsedNote;
  readonly remote?: RemoteLoads;
  /** The editor's chips' states, so links print as they read on screen (R-3.6.96). */
  readonly linkStates?: ReadonlyMap<string, LinkState>;
}) {
  const env: ReadOnlyEnv = { vault, print: true, revision: 0, onOpenPdf: nothing, openNote: nothing, openLink: nothing, ...(remote === undefined ? {} : { remote }) };
  return (
    <ReadOnlyEnvProvider value={env}>
      <ReadOnlyNote path={path} text={text} parsed={parsed} linkStates={linkStates ?? new Map()} />
    </ReadOnlyEnvProvider>
  );
}
