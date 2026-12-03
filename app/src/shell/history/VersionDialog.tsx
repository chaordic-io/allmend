// SPDX-License-Identifier: AGPL-3.0-or-later
// One version of a note, read-only (R-3.6.112): drawn as the note reads, or compared with the
// current text line by line, with "Restore this version", which asks first and can be undone
// (docs/proposals/version-history.md §Q-a 3 (a)).
import { saveOpenEditor } from "../editor/openEditor";
import { useId, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { ContentHash, NotePath, NoteVersion, VaultId } from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { ActorName } from "../changes/describe";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { Dialog } from "../Dialog";
import { formatInstant } from "../format";
import { ChoiceDialog } from "../notes/NotesDialogs";
import { ReadOnlyEnvProvider, ReadOnlyNote, type ReadOnlyEnv } from "../print/ReadOnlyNote";
import { useUndoToast } from "../tasks/useTaskActions";
import { useLoad } from "../useLoad";
import { Comparison } from "./Comparison";

const nothing = () => undefined;

/** A version, read-only, with Compare and Restore (R-3.6.112). */
export function VersionDialog({ vault, path, version, onClose }: { readonly vault: VaultId; readonly path: NotePath; readonly version: NoteVersion; readonly onClose: () => void }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const undoToast = useUndoToast();
  const fail = useReportError();
  const { preference } = useDateFormat();
  const { revision, bump } = useAppState();
  const titleId = useId();
  const [compare, setCompare] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const text = useLoad(() => core.readVersion(vault, path, version.change), [core, vault, path, version.change, revision]);
  const time = formatInstant(intl, version.at, preference);
  const env: ReadOnlyEnv = { vault, print: false, revision, onOpenPdf: nothing, openNote: nothing, openLink: nothing };

  const restore = async () => {
    setBusy(true);
    try {
      // Text typed in the note's editor and not yet saved is saved first, so the restore replaces
      // what the person sees and the editor never merges it back over the restore (E13); if it
      // can't be saved, nothing is restored.
      const unsaved = await saveOpenEditor(vault, path);
      if (unsaved !== null) throw unsaved;
      // The note as it is now: the restore is refused if it changes before the write (R-3.10.41).
      const expected: ContentHash | null = await core.readNote(vault, path).then(
        (doc) => doc.hash,
        (raw: unknown) => {
          if (toCoreError(raw).code === "notFound") return null;
          throw raw;
        },
      );
      const result = await core.restoreVersion(vault, path, version.change, expected);
      bump();
      onClose();
      undoToast(vault, result, t("history.restored", { time }), t("changes.undone"));
    } catch (raw) {
      setBusy(false);
      setConfirming(false);
      fail(raw);
    }
  };

  return (
    <>
      <Dialog labelledBy={titleId} onClose={onClose} className="dialog--wide">
        <h2 id={titleId} className="dialog__title">
          {t("history.versionTitle", { time })}
        </h2>
        <p className="history__who">
          <ActorName actor={version.actor} />
        </p>
        <div className="segmented" role="group" aria-label={t("history.show")}>
          <button type="button" className="button button--small" aria-pressed={!compare} onClick={() => { setCompare(false); }}>
            {t("history.thisVersion")}
          </button>
          <button type="button" className="button button--small" aria-pressed={compare} onClick={() => { setCompare(true); }}>
            {t("history.compare")}
          </button>
        </div>
        <div className="history__view">
          {text.status === "loading" && <p className="section__status">{t("list.loading")}</p>}
          {text.status === "error" && <CoreErrorMessage error={text.error} />}
          {text.status === "ready" &&
            (compare ? (
              <Comparison
                lines={text.value.compare}
                labels={{ same: t("history.noDifference"), removed: t("history.onlyThen"), added: t("history.onlyNow"), removedLine: (line) => t("history.lineRemoved", { line }), addedLine: (line) => t("history.lineAdded", { line }) }}
              />
            ) : (
              <ReadOnlyEnvProvider value={env}>
                <ReadOnlyNote path={text.value.path} text={text.value.text} parsed={text.value.parsed} linkStates={new Map()} />
              </ReadOnlyEnvProvider>
            ))}
        </div>
        <div className="dialog__actions">
          <button type="button" className="button" onClick={onClose}>
            {t("history.closeVersion")}
          </button>
          {version.current ? (
            <span className="badge">{t("history.current")}</span>
          ) : (
            <button
              type="button"
              className="button button--primary"
              disabled={text.status !== "ready"}
              onClick={() => {
                setConfirming(true);
              }}
            >
              {t("history.restore")}
            </button>
          )}
        </div>
      </Dialog>
      {confirming && (
        <ChoiceDialog
          title={t("history.restoreTitle", { time })}
          onClose={() => {
            setConfirming(false);
          }}
          body={() => <p>{t("history.restoreBody")}</p>}
          action={
            <button type="button" className="button button--primary" disabled={busy} onClick={() => void restore()}>
              {t("history.restoreConfirm")}
            </button>
          }
        />
      )}
    </>
  );
}
