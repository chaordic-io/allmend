// SPDX-License-Identifier: AGPL-3.0-or-later
import { useIntl } from "react-intl";
import { useCore } from "../core/CoreProvider";
import type { Conflict, ConflictSide, NotePath, VaultId } from "../core/types";
import { useT } from "../i18n/useT";
import { formatHash } from "../routing/routes";
import { useAppState, useInVault } from "./AppState";
import { ActorName } from "./changes/describe";
import { useReportError } from "./CoreErrorMessage";
import { formatInstant, GLYPHS } from "./format";
import { useDateFormat } from "../i18n/I18nProvider";

function Side({ label, side }: { readonly label: string; readonly side: ConflictSide }) {
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  return (
    <div className="conflict__side">
      <p className="conflict__who">
        {label}
        {GLYPHS.separator}
        <ActorName actor={side.actor} />
        {GLYPHS.separator}
        {formatInstant(intl, side.at, dateFormat)}
      </p>
      <pre className="conflict__text">{side.text}</pre>
    </div>
  );
}

/** The note a conflict card is about, as a link to it: on the conflicts page, where cards of many notes are listed. */
export function ConflictNoteLink({ conflict }: { readonly conflict: { readonly vault: VaultId; readonly path: NotePath; readonly note_title: string } }) {
  const inVault = useInVault();
  return (
    <a className="conflict__note" href={formatHash({ section: "notes", path: conflict.path, ...inVault(conflict.vault) })}>
      {conflict.note_title}
    </a>
  );
}

/** 06 "Conflicts": a conflict callout as a card with keep mine, keep theirs and keep both. */
export function ConflictCard({ conflict, showNote }: { readonly conflict: Conflict; readonly showNote: boolean }) {
  const t = useT();
  const core = useCore();
  const report = useReportError();
  const { bump } = useAppState();
  const resolve = (keep: "mine" | "theirs" | "both") => {
    core.applyOps(conflict.vault, [{ kind: "resolve_conflict", vault: conflict.vault, path: conflict.path, conflict: conflict.id, keep }]).then(() => {
      bump();
    }, (raw: unknown) => {
      report(raw);
    });
  };
  return (
    <article className="conflict" aria-label={t("conflict.label", { note: conflict.note_title })}>
      {showNote && <ConflictNoteLink conflict={conflict} />}
      <div className="conflict__sides">
        <Side label={t("conflict.mine")} side={conflict.mine} />
        <Side label={t("conflict.theirs")} side={conflict.theirs} />
      </div>
      <div className="dialog__actions">
        <button
          type="button"
          className="button"
          onClick={() => {
            resolve("mine");
          }}
        >
          {t("conflict.keepMine")}
        </button>
        <button
          type="button"
          className="button"
          onClick={() => {
            resolve("theirs");
          }}
        >
          {t("conflict.keepTheirs")}
        </button>
        <button
          type="button"
          className="button button--primary"
          onClick={() => {
            resolve("both");
          }}
        >
          {t("conflict.keepBoth")}
        </button>
      </div>
    </article>
  );
}
