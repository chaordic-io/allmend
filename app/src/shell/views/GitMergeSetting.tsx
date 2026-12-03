// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings → Vaults, "Use Allmend's merge with git" (R-3.6.143; R-3.3.119, R-3.3.120): for each
// vault in a git repository, what setting git's merge up writes (the `.gitattributes` line, the
// config file and its section), written on the person's word. A build that carries no CLI for git
// to run says that `allmend init --git` from a terminal does it.
import { useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { GitMerge, VaultSummary } from "../../core/types";
import { useRichT, useT } from "../../i18n/useT";
import { CLI_NAME } from "../../product";
import { useAppState } from "../AppState";
import { toCoreError } from "../../core/errors";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { useLoad } from "../useLoad";
import { Copyable } from "./ConnectDialog";

function VaultGitMerge({ vault }: { readonly vault: VaultSummary }) {
  const t = useT();
  const richT = useRichT();
  const core = useCore();
  const fail = useReportError();
  const { revision, bump } = useAppState();
  const [open, setOpen] = useState(false);
  const [written, setWritten] = useState(false);
  // Only `unavailable` (no git repository, or no folder on this computer) means nothing to
  // offer; any other failure is shown in the row (E9).
  const merge = useLoad<GitMerge | null>(
    () =>
      core.gitMerge(vault.id, false).catch((raw: unknown) => {
        if (toCoreError(raw).code === "unavailable") return null;
        throw raw;
      }),
    [core, vault.id, revision],
  );
  const title = t("settings.gitMerge.title", { vault: vault.name });
  if (merge.status === "error")
    return (
      <li className="list__row settings__git">
        <span className="list__title">{title}</span>
        <CoreErrorMessage error={merge.error} />
      </li>
    );
  if (merge.status !== "ready" || merge.value === null) return null;
  const setup = merge.value;
  if (setup.kind === "no_cli")
    return (
      <li className="list__row settings__git">
        <span className="list__title">{title}</span>
        <span className="list__detail">{t("settings.gitMerge.noCli", { command: `${CLI_NAME} init --git` })}</span>
      </li>
    );
  const needed = setup.attributes_needed || setup.config_needed;
  // A driver line that names another program (an allmend that moved) is said, with its command,
  // before it is rewritten; a section that names none is said as such (R-3.3.120).
  const driver = written ? null : setup.config_driver;
  return (
    <li className="list__row settings__git">
      <span className="list__title">{title}</span>
      {driver !== null && (
        <p className="list__detail">
          {driver === "" ? t("settings.gitMerge.noDriver") : richT("settings.gitMerge.staleDriver", { driver: <code>{driver}</code> })}
        </p>
      )}
      {written ? (
        <span className="list__detail" role="status">
          {t("settings.gitMerge.written")}
        </span>
      ) : !needed ? (
        <span className="list__detail">{t("settings.gitMerge.done")}</span>
      ) : open ? (
        <div className="settings__git-plan">
          <p className="list__detail">{t("settings.gitMerge.explain")}</p>
          {setup.attributes_needed && <Copyable label={t("settings.gitMerge.attributes")} text={setup.attributes_line} />}
          {setup.config_needed && <Copyable label={t("settings.gitMerge.config", { path: setup.config })} text={setup.config_section} />}
          <div className="dialog__actions">
            <button
              type="button"
              className="button"
              onClick={() => {
                setOpen(false);
              }}
            >
              {t("settings.gitMerge.cancel")}
            </button>
            <button
              type="button"
              className="button button--primary"
              onClick={() => {
                core.gitMerge(vault.id, true).then(() => {
                  setWritten(true);
                  bump();
                }, fail);
              }}
            >
              {t("settings.gitMerge.write")}
            </button>
          </div>
        </div>
      ) : (
        <button
          type="button"
          className="button"
          onClick={() => {
            setOpen(true);
          }}
        >
          {t("settings.gitMerge.show")}
        </button>
      )}
    </li>
  );
}

/** The git rows of Settings → Vaults: one per open vault in a git repository (R-3.6.143). */
export function GitMergeSetting({ vaults }: { readonly vaults: readonly VaultSummary[] }) {
  return (
    <ul className="list">
      {vaults.map((vault) => (
        <VaultGitMerge key={vault.id} vault={vault} />
      ))}
    </ul>
  );
}
