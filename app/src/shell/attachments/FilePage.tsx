// SPDX-License-Identifier: AGPL-3.0-or-later
// A file that is not a note, opened from the notes tree as a page in the main area (R-3.6.63,
// docs/proposals/files-in-the-tree.md): a PDF's pages or an image, "Open in system viewer" on
// desktop or "Download" on the web, and "Linked from", the notes whose links resolve to it. What
// the file is (its size, the notes linking to it, by title) comes from the core for this file
// alone (`fileInfo`), its bytes from `readFile`.
import { useIntl } from "react-intl";
import { usePane } from "../layout/pane";
import { useCore } from "../../core/CoreProvider";
import type { NotePath, VaultSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";
import { formatHash } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { GLYPHS } from "../format";
import { useLoad } from "../useLoad";
import { PdfPages, useFileUrl, useOpenAttachment } from "./Attachments";
import { parentOf } from "../notes/tree";
import { fileNameOf, formatSize, kindOf } from "./files";

function ImageView({ vault, path, name }: { readonly vault: VaultSummary; readonly path: NotePath; readonly name: string }) {
  const t = useT();
  const { revision } = useAppState();
  const url = useFileUrl(vault.id, path, revision);
  if (url.status === "loading") return <p className="section__status">{t("list.loading")}</p>;
  if (url.status === "error") return <p className="section__status section__status--error">{t("attach.missing", { name })}</p>;
  // Shown through <img> from a blob: URL only, as an embed is (R-3.6.40).
  return <img className="file-page__image" src={url.value} alt={name} />;
}

export function FilePage({ vault, path, page }: { readonly vault: VaultSummary; readonly path: NotePath; readonly page?: number | undefined }) {
  const t = useT();
  const headingId = usePane().headingId;
  const intl = useIntl();
  const core = useCore();
  const platform = usePlatform();
  const inVault = useInVault();
  const { revision } = useAppState();
  const openAttachment = useOpenAttachment(vault.id);
  const name = fileNameOf(path);
  const kind = kindOf(path);
  // This file alone, so a change elsewhere in the vault costs one storage call, not one per file.
  const file = useLoad(() => core.fileInfo(vault.id, path), [core, vault.id, path, revision]);
  if (file.status === "error" && file.error.code === "notFound") return <p className="section__status">{t("attach.missing", { name })}</p>;
  if (file.status === "error") return <CoreErrorMessage error={file.error.code} />;
  if (file.status === "loading") return <p className="section__status">{t("list.loading")}</p>;
  const info = file.value;
  const folder = parentOf(path);
  return (
    <article className="file-page" aria-labelledby={headingId}>
      <header className="section__header file-page__header">
        <h1 id={headingId} className="section__title">
          {name}
        </h1>
        <p className="file-page__detail">
          {folder === "" ? t("notes.topLevel") : folder}
          {GLYPHS.separator}
          {formatSize(intl, info.size)}
        </p>
        <button
          type="button"
          className="button"
          onClick={() => {
            openAttachment(path);
          }}
        >
          {t(platform.openFile === undefined ? "attach.download" : "attach.openSystem")}
        </button>
      </header>
      {kind === "pdf" && (
        <PdfPages
          key={`${path}|${String(info.size)}|${String(page)}`}
          vault={vault.id}
          path={path}
          className="pdf-viewer file-page__pages"
          {...(page === undefined ? {} : { page })}
        />
      )}
      {kind === "image" && <ImageView vault={vault} path={path} name={name} />}
      <section className="file-page__links" aria-labelledby="file-page-links">
        <h2 id="file-page-links" className="section-head__title">
          {t("file.linkedFrom")}
        </h2>
        {info.linkedFrom.length === 0 ? (
          <p className="section__status">{t("file.noLinks")}</p>
        ) : (
          <ul className="file-page__list">
            {info.linkedFrom.map((note) => (
              <li key={note.path}>
                <a href={formatHash({ section: "notes", path: note.path, ...inVault(vault.id) })}>{note.title}</a>
              </li>
            ))}
          </ul>
        )}
      </section>
    </article>
  );
}

export default FilePage;
