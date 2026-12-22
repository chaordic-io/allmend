// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../core/CoreProvider";
import type { Conflict, ConflictKeep, ConflictSide, NotePath, VaultId } from "../core/types";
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
      {/* A conflict copy's sides have no text: the files are what differs. */}
      {side.text !== "" && <pre className="conflict__text">{side.text}</pre>}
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

/**
 * 06 "Conflicts": a conflict callout as a card with Keep mine, Keep theirs and Keep both (R-3.6.24).
 * Keep theirs is off, with "Edit the note to choose", when the core no longer knows the local text
 * it would replace (app-sync §Q10). A conflict copy of a file that is not a note (R-3.4.15) offers
 * "Keep this version" (the copy's content in place of the file's) and "Delete the copy".
 */
export function ConflictCard({ conflict, showNote }: { readonly conflict: Conflict; readonly showNote: boolean }) {
  const t = useT();
  const core = useCore();
  const report = useReportError();
  const { bump } = useAppState();
  const hintId = useId();
  const resolve = (keep: ConflictKeep) => {
    core.applyOps(conflict.vault, [{ kind: "resolve_conflict", vault: conflict.vault, path: conflict.path, conflict: conflict.id, keep }]).then(() => {
      bump();
    }, (raw: unknown) => {
      report(raw);
    });
  };
  const button = (keep: ConflictKeep, label: string, primary = false, disabled = false) => (
    <button
      type="button"
      className={primary ? "button button--primary" : "button"}
      disabled={disabled}
      aria-describedby={disabled ? hintId : undefined}
      onClick={() => {
        resolve(keep);
      }}
    >
      {label}
    </button>
  );
  if (conflict.kind === "copy") {
    const copy = conflict.copy ?? conflict.path;
    return (
      <article className="conflict" aria-label={t("conflict.copyLabel", { file: conflict.path })}>
        <p className="conflict__who">
          {t("conflict.copyOf", { copy, file: conflict.path })}
        </p>
        <div className="conflict__sides">
          <Side label={t("conflict.copyFile")} side={conflict.mine} />
          <Side label={t("conflict.copyCopy")} side={conflict.theirs} />
        </div>
        <div className="dialog__actions">
          {button("theirs", t("conflict.keepCopy"))}
          {button("mine", t("conflict.deleteCopy"), true)}
        </div>
      </article>
    );
  }
  const theirsOff = !conflict.keep_theirs;
  return (
    <article className="conflict" aria-label={t("conflict.label", { note: conflict.note_title })}>
      {showNote && <ConflictNoteLink conflict={conflict} />}
      <div className="conflict__sides">
        <Side label={t("conflict.mine")} side={conflict.mine} />
        <Side label={t("conflict.theirs")} side={conflict.theirs} />
      </div>
      <div className="dialog__actions">
        {button("mine", t("conflict.keepMine"))}
        {button("theirs", t("conflict.keepTheirs"), false, theirsOff)}
        {button("both", t("conflict.keepBoth"), true)}
      </div>
      {theirsOff && (
        <p id={hintId} className="conflict__hint">
          {t("conflict.editToChoose")}
        </p>
      )}
    </article>
  );
}
