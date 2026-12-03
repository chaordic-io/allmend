// SPDX-License-Identifier: AGPL-3.0-or-later
// "Recently deleted" (R-3.6.115; docs/proposals/version-history.md step 4, §Q-a 5 (a)): the notes
// each mounted vault's history saw deleted within its retention period, newest first, with
// Restore, which brings the note back as a new change (R-3.10.41) and opens it: at its path, or
// under "<name> (restored <date>)" when that path is taken by then.
import { useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { DeletedNote, NotePath } from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { useAppState, useInVault } from "../AppState";
import { parseActor } from "../changes/describe";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { EmptyState } from "../EmptyState";
import { formatInstant } from "../format";
import { go } from "../go";
import { fileStem } from "../notes/tree";
import { formatHash } from "../../routing/routes";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";

/** Every mounted vault's recently deleted notes, newest first, each with Restore (R-3.6.115). */
export function RecentlyDeleted() {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const toast = useToast();
  const fail = useReportError();
  const inVault = useInVault();
  const { preference } = useDateFormat();
  const { vaults, revision, bump } = useAppState();
  // The deletes whose restore is running: their Restore waits, so a second press never asks
  // again for a note the first already brought back.
  const [restoring, setRestoring] = useState<ReadonlySet<string>>(new Set());
  const several = (vaults?.length ?? 0) > 1;
  const ids = (vaults ?? []).map((v) => v.id);
  const deleted = useLoad(
    () =>
      Promise.all(ids.map((id) => core.deletedNotes(id))).then((lists) =>
        lists.flat().sort((a, b) => Date.parse(b.deleted_at) - Date.parse(a.deleted_at) || a.path.localeCompare(b.path)),
      ),
    [core, ids.join("\n"), revision],
  );

  const key = (note: DeletedNote) => `${note.vault}:${note.change}`;
  const restore = (note: DeletedNote, title: string) => {
    if (restoring.has(key(note))) return;
    setRestoring((s) => new Set(s).add(key(note)));
    const done = () => {
      setRestoring((s) => {
        const next = new Set(s);
        next.delete(key(note));
        return next;
      });
    };
    core.restoreVersion(note.vault, note.path, note.change, null).then(
      (result) => {
        const path: NotePath = result.created ?? note.path;
        // Its row stays waiting until the list is read again without it.
        bump();
        toast({ text: path === note.path ? t("deleted.restored", { title }) : t("deleted.restoredAs", { title, path }) });
        go(formatHash({ section: "notes", path, ...inVault(note.vault) }));
      },
      (raw: unknown) => {
        done();
        fail(raw);
      },
    );
  };

  if (deleted.status === "loading") return <p className="section__status">{t("list.loading")}</p>;
  if (deleted.status === "error") return <CoreErrorMessage error={deleted.error} />;
  if (deleted.value.length === 0) return <EmptyState title={t("deleted.emptyTitle")} body={t("deleted.emptyBody")} />;
  return (
    <>
      <p className="detail__empty">{t("deleted.help")}</p>
      <ul className="list">
        {deleted.value.map((note) => {
          const title = note.title ?? fileStem(note.path);
          const vault = vaults?.find((v) => v.id === note.vault);
          return (
            <li key={key(note)} className="list__row list__row--actions">
              <span className="list__title">{title}</span>
              <span className="list__detail">{t("deleted.by", { actor: t("changes.overwrote.author", parseActor(note.actor)), time: formatInstant(intl, note.deleted_at, preference) })}</span>
              {/* Where it was, and with several vaults open, which vault. */}
              <span className="list__detail">{several && vault !== undefined ? t("deleted.whereIn", { vault: vault.name, path: note.path }) : note.path}</span>
              <button
                type="button"
                className="button"
                aria-label={t("deleted.restoreThis", { title })}
                disabled={restoring.has(key(note))}
                onClick={() => {
                  restore(note, title);
                }}
              >
                {t("deleted.restore")}
              </button>
            </li>
          );
        })}
      </ul>
    </>
  );
}
