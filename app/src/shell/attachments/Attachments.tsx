// SPDX-License-Identifier: AGPL-3.0-or-later
// Attachments in the UI (06 "Attachments", R-3.6.36, R-3.6.37): an embedded image as an <img> of
// the file's bytes, a PDF as a card with its first page, any other file as a card with its name
// and size; opening a file (the system app on desktop, a download on the web) and the in-app PDF
// viewer. Every path comes from the core (resolveLink, addAttachment, TaskDetail); the bytes from
// `readFile`. Nothing here parses a file name into a path.
import { createContext, useCallback, useContext, useEffect, useId, useRef, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { CoreApi } from "../../core/api";
import type { AttachmentInfo, LinkRef, NotePath, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";
import { Dialog } from "../Dialog";
import { ERROR_MESSAGES } from "../errors";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";
import { fileNameOf, formatSize, kindOf, mimeOf } from "./files";
import { openPdf, type PdfDocument } from "./pdf";

/** A blob of a file's bytes, with the type an <img> needs to show it (an SVG as an image). */
function blobOf(bytes: Uint8Array, path: string): Blob {
  return new Blob([new Uint8Array(bytes)], { type: mimeOf(path) });
}

/** Opening a vault file that is not a note: the system's app on desktop, a download on the web. */
export function useOpenAttachment(vault: VaultId): (path: NotePath) => void {
  const open = useOpenVaultFile();
  return useCallback(
    (path: NotePath) => {
      open(vault, path);
    },
    [open, vault],
  );
}

/** As {@link useOpenAttachment}, for a file of any open vault (a task list of all vaults). */
export function useOpenVaultFile(): (vault: VaultId, path: NotePath) => void {
  const core = useCore();
  const platform = usePlatform();
  const toast = useToast();
  const t = useT();
  return useCallback(
    (vault: VaultId, path: NotePath) => {
      const name = fileNameOf(path);
      const failed = (raw: unknown) => {
        toast({ text: t("attach.openFailed", { name, reason: t(ERROR_MESSAGES[toCoreError(raw).code]) }) });
      };
      if (platform.openFile !== undefined) {
        platform.openFile(vault, path).catch(failed);
        return;
      }
      core.readFile(vault, path).then((bytes) => {
        download(blobOf(bytes, path), name);
      }, failed);
    },
    [core, platform, toast, t],
  );
}

/**
 * How long a download's blob: URL stays valid after the click. Some browsers (Safari, Firefox in
 * some setups) fetch it only after the click returns, and a URL revoked by then saves nothing;
 * FileSaver.js waits 40 s for the same reason.
 */
export const DOWNLOAD_URL_MS = 40_000;

/** Hands a blob to the browser as a download named `name`. */
export function download(blob: Blob, name: string): void {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = name;
  anchor.rel = "noopener";
  anchor.click();
  window.setTimeout(() => {
    URL.revokeObjectURL(url);
  }, DOWNLOAD_URL_MS);
}

type Loaded<T> = { readonly status: "loading" } | { readonly status: "ready"; readonly value: T } | { readonly status: "error" };

/**
 * The vault revision a load is made at. A load that came back empty or failed is made again at
 * the current `revision`, so a file that arrives later (synced after its note, or copied in by
 * hand) shows once the vault changes; one that loaded stays at its revision, so a file is not read
 * again on every change. Updated while rendering (React's "information from earlier renders").
 */
function useAttempt(revision: number): { readonly at: number; readonly retryIf: (failed: boolean) => void } {
  const [at, setAt] = useState(revision);
  return {
    at,
    retryIf: (failed) => {
      if (failed && revision !== at) setAt(revision);
    },
  };
}

/**
 * A blob: URL of a vault file's bytes, revoked when the component goes or the path changes; one
 * that couldn't be read is read again when the vault's `revision` moves on.
 */
export function useFileUrl(vault: VaultId, path: NotePath, revision = 0): Loaded<string> {
  const core = useCore();
  const [state, setState] = useState<{ key: string; loaded: Loaded<string> }>({ key: "", loaded: { status: "loading" } });
  const attempt = useAttempt(revision);
  attempt.retryIf(state.loaded.status === "error");
  const key = `${vault}|${path}|${String(attempt.at)}`;
  useEffect(() => {
    let alive = true;
    let url: string | null = null;
    core.readFile(vault, path).then(
      (bytes) => {
        if (!alive) return;
        url = URL.createObjectURL(blobOf(bytes, path));
        setState({ key, loaded: { status: "ready", value: url } });
      },
      () => {
        if (alive) setState({ key, loaded: { status: "error" } });
      },
    );
    return () => {
      alive = false;
      if (url !== null) URL.revokeObjectURL(url);
    };
  }, [core, vault, path, key]);
  return state.key === key ? state.loaded : { status: "loading" };
}

/**
 * Whether the embeds are in the print view (R-3.6.52): they draw at once rather than when they
 * scroll into view (the print view is never on screen, so no observer would ever see them), and
 * offer no buttons.
 */
export const InPrint = createContext(false);

/** Calls `onVisible` once the element scrolls into view (at once where there is no observer). */
export function useVisible(onVisible: () => void): (element: HTMLElement | null) => (() => void) | undefined {
  const atOnce = useContext(InPrint);
  const seen = useRef(false);
  const callback = useRef(onVisible);
  useEffect(() => {
    callback.current = onVisible;
  });
  return useCallback((element: HTMLElement | null): (() => void) | undefined => {
    if (element === null || seen.current) return undefined;
    const show = () => {
      if (seen.current) return;
      seen.current = true;
      callback.current();
    };
    if (atOnce || typeof IntersectionObserver === "undefined") {
      show();
      return undefined;
    }
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        observer.disconnect();
        show();
      }
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [atOnce]);
}

/**
 * Calls `onChange` each time the element comes into or goes out of view, within `margin` of it
 * (at once, as in view, where there is no observer).
 */
export function useInView(onChange: (inView: boolean) => void, margin: string): (element: HTMLElement | null) => (() => void) | undefined {
  const atOnce = useContext(InPrint);
  const callback = useRef(onChange);
  useEffect(() => {
    callback.current = onChange;
  });
  return useCallback(
    (element: HTMLElement | null): (() => void) | undefined => {
      if (element === null) return undefined;
      if (atOnce || typeof IntersectionObserver === "undefined") {
        callback.current(true);
        return undefined;
      }
      const observer = new IntersectionObserver(
        (entries) => {
          const entry = entries.at(-1);
          if (entry !== undefined) callback.current(entry.isIntersecting);
        },
        // The nearest scrolling viewer is the root: a margin grows only the root's rectangle, and
        // every scrolling ancestor still clips the target, so with the viewport as root no page
        // inside `.pdf-viewer` would count as near (it would be let go as soon as it scrolled out).
        { root: element.closest(".pdf-viewer"), rootMargin: margin },
      );
      observer.observe(element);
      return () => {
        observer.disconnect();
      };
    },
    [margin, atOnce],
  );
}

/**
 * An open PDF for as long as the component shows it, or until `release` closes it early; opened
 * once `start` is called. A released document keeps its page count but draws nothing more.
 */
function usePdf(vault: VaultId, path: NotePath): { pdf: Loaded<PdfDocument>; start: () => void; release: () => void } {
  const core = useCore();
  const [started, setStarted] = useState(false);
  const [pdf, setPdf] = useState<Loaded<PdfDocument>>({ status: "loading" });
  const open = useRef<PdfDocument | null>(null);
  useEffect(() => {
    if (!started) return;
    let alive = true;
    core
      .readFile(vault, path)
      .then((bytes) => openPdf(bytes))
      .then(
        (opened) => {
          if (!alive) {
            opened.destroy();
            return;
          }
          open.current = opened;
          setPdf({ status: "ready", value: opened });
        },
        () => {
          if (alive) setPdf({ status: "error" });
        },
      );
    return () => {
      alive = false;
      open.current?.destroy();
      open.current = null;
    };
  }, [core, vault, path, started]);
  return {
    pdf,
    start: useCallback(() => {
      setStarted(true);
    }, []),
    release: useCallback(() => {
      open.current?.destroy();
      open.current = null;
    }, []),
  };
}

/** A page's shape before it is drawn or read: A4 portrait, width over height. */
const DEFAULT_PAGE_ASPECT = 210 / 297;

/**
 * One page of an open PDF, drawn when it scrolls into view. With `offscreen` "release", a page
 * far out of view gives its canvas memory back and is drawn again when it returns, keeping its
 * place at the page's shape meanwhile; `onDrawn` is told once the first drawing settles.
 */
function PdfPage({
  doc,
  page,
  width,
  label,
  offscreen = "keep",
  onDrawn,
  shape = DEFAULT_PAGE_ASPECT,
}: {
  readonly doc: PdfDocument;
  readonly page: number;
  readonly width: number;
  readonly label: string;
  readonly offscreen?: "keep" | "release";
  readonly onDrawn?: () => void;
  /** The page's shape before it is drawn, when read ahead (opening at a page). */
  readonly shape?: number;
}) {
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const [failed, setFailed] = useState(false);
  // Until the first drawing settles the page is loading: a print waits for it (R-3.6.52).
  const [settled, setSettled] = useState(false);
  const [aspect, setAspect] = useState(shape);
  // What the canvas holds, whether a drawing runs, and whether the page is in view now.
  const drawn = useRef(false);
  const drawing = useRef(false);
  const broken = useRef(false);
  const visible = useRef(false);
  const told = useRef(false);
  const onDrawnRef = useRef(onDrawn);
  useEffect(() => {
    onDrawnRef.current = onDrawn;
  });
  const settle = (inView: boolean) => {
    visible.current = inView;
    const el = canvas.current;
    // A drawing in progress finishes first; it looks again when it settles.
    if (el === null || drawing.current || broken.current) return;
    if (inView && !drawn.current) {
      drawing.current = true;
      doc.render(page, el, width).then(
        () => {
          drawn.current = true;
          if (el.width > 0 && el.height > 0) setAspect(el.width / el.height);
        },
        () => {
          broken.current = true;
          setFailed(true);
        },
      ).finally(() => {
        drawing.current = false;
        if (!told.current) {
          told.current = true;
          setSettled(true);
          onDrawnRef.current?.();
        }
        settle(visible.current);
      });
    } else if (!inView && drawn.current && offscreen === "release") {
      // Zero by zero frees the backing store; the style keeps the page's place.
      el.width = 0;
      el.height = 0;
      drawn.current = false;
    }
  };
  // Pages within a screen of the view are drawn ahead; pages further away are let go.
  const observe = useInView(settle, "100% 0px");
  return (
    <canvas
      ref={(element) => {
        canvas.current = element;
        return observe(element);
      }}
      className={`pdf-page${failed ? " pdf-page--failed" : settled ? "" : " pdf-page--loading"}`}
      style={{ width, aspectRatio: String(aspect) }}
      data-page={page}
      role="img"
      aria-label={label}
    />
  );
}

/** The width a PDF card draws its first page at, in CSS pixels. */
const THUMBNAIL_WIDTH = 120;

/** An embedded PDF: its first page, name and page count; a click opens the viewer (R-3.6.37). */
export function PdfCard({ vault, path, onOpen }: { readonly vault: VaultId; readonly path: NotePath; readonly onOpen: (path: NotePath) => void }) {
  const t = useT();
  const name = fileNameOf(path);
  const { pdf, start, release } = usePdf(vault, path);
  const observe = useVisible(start);
  return (
    <button
      ref={observe}
      type="button"
      className={`attachment-card attachment-card--pdf${pdf.status === "loading" ? " attachment-card--loading" : ""}`}
      aria-label={t("attach.open", { name })}
      onClick={() => {
        onOpen(path);
      }}
    >
      <span className="attachment-card__preview">
        {/* The card needs the document only for its count and first page: it is closed once that
            is drawn, so a note full of PDFs doesn't keep each one parsed in memory. */}
        {pdf.status === "ready" && pdf.value.pages > 0 && (
          <PdfPage doc={pdf.value} page={1} width={THUMBNAIL_WIDTH} label={t("attach.page", { page: 1, count: pdf.value.pages })} onDrawn={release} />
        )}
        {pdf.status !== "ready" && <FileIcon />}
      </span>
      <span className="attachment-card__text">
        <span className="attachment-card__name">{name}</span>
        <span className="attachment-card__detail">
          {pdf.status === "ready" ? t("attach.pages", { count: pdf.value.pages }) : pdf.status === "error" ? t("attach.unreadable") : t("list.loading")}
        </span>
      </span>
    </button>
  );
}

/**
 * Every page of a PDF, scrolled inside its own `.pdf-viewer` box, each drawn when it scrolls
 * near the view and let go when it is far (R-3.6.37): what the viewer dialog and a PDF's page in
 * the main area (R-3.6.63) show.
 */
export function PdfPages({
  vault,
  path,
  className = "pdf-viewer",
  page,
}: {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly className?: string;
  /** Scrolled to this 1-based page once open (a search hit's page, R-3.2.48). */
  readonly page?: number;
}) {
  const t = useT();
  const { pdf, start } = usePdf(vault, path);
  const [width, setWidth] = useState(0);
  useEffect(start, [start]);
  const box = useRef<HTMLDivElement | null>(null);
  // Opening at a page: the shapes of the pages before it are read first (pdf.js gives them
  // without drawing), so the page lands where it is, whatever the sizes of the pages above.
  const doc = pdf.status === "ready" ? pdf.value : null;
  const target = page === undefined || doc === null ? null : Math.min(page, doc.pages);
  const [shapes, setShapes] = useState<{ readonly doc: PdfDocument; readonly of: readonly number[] } | null>(null);
  useEffect(() => {
    if (doc === null || target === null || target <= 1) return;
    let alive = true;
    const ahead = doc.aspect === undefined ? Promise.resolve([]) : Promise.all(Array.from({ length: target - 1 }, (_, i) => doc.aspect?.(i + 1) ?? Promise.resolve(DEFAULT_PAGE_ASPECT)));
    void ahead.then(
      (of) => {
        if (alive) setShapes({ doc, of });
      },
      () => {
        if (alive) setShapes({ doc, of: [] });
      },
    );
    return () => {
      alive = false;
    };
  }, [doc, target]);
  const ready = target === null || target <= 1 || shapes?.doc === doc;
  useEffect(() => {
    if (!ready || target === null || width === 0) return;
    box.current?.querySelector(`[data-page="${String(target)}"]`)?.scrollIntoView({ block: "start" });
  }, [ready, target, width]);
  const shapeOf = (n: number) => (shapes?.doc === doc ? shapes.of[n - 1] : undefined);
  return (
    <div
      className={className}
      ref={(element) => {
        box.current = element;
        // jsdom and a hidden dialog report no width: the pages are drawn at a readable default.
        if (element !== null && width === 0) setWidth(element.clientWidth > 0 ? element.clientWidth : 800);
      }}
    >
      {/* Opening at a page, the shapes of the pages before it are still being read: still loading. */}
      {(pdf.status === "loading" || (pdf.status === "ready" && !ready)) && <p className="section__status">{t("list.loading")}</p>}
      {pdf.status === "error" && <p className="section__status section__status--error">{t("attach.unreadable")}</p>}
      {pdf.status === "ready" &&
        width > 0 &&
        ready &&
        Array.from({ length: pdf.value.pages }, (_, i) => (
          <PdfPage
            key={i}
            doc={pdf.value}
            page={i + 1}
            width={width}
            offscreen="release"
            label={t("attach.page", { page: i + 1, count: pdf.value.pages })}
            shape={shapeOf(i + 1) ?? DEFAULT_PAGE_ASPECT}
          />
        ))}
    </div>
  );
}

/** The in-app PDF viewer: every page, scrolled; the system viewer on desktop, a download on the web. */
export function PdfViewer({ vault, path, onClose }: { readonly vault: VaultId; readonly path: NotePath; readonly onClose: () => void }) {
  const t = useT();
  const platform = usePlatform();
  const openAttachment = useOpenAttachment(vault);
  const titleId = useId();
  const name = fileNameOf(path);
  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="dialog--viewer">
      <h2 id={titleId} className="dialog__title">
        {name}
      </h2>
      <PdfPages vault={vault} path={path} />
      <div className="dialog__actions">
        <button
          type="button"
          className="button"
          onClick={() => {
            openAttachment(path);
          }}
        >
          {t(platform.openFile === undefined ? "attach.download" : "attach.openSystem")}
        </button>
        <button type="button" className="button button--primary" onClick={onClose}>
          {t("attach.close")}
        </button>
      </div>
    </Dialog>
  );
}

function FileIcon() {
  return (
    <svg className="attachment-card__icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M6 3h8l4 4v14H6z M14 3v4h4" />
    </svg>
  );
}

/**
 * The vault's attachments at `revision`, asked of the core once however many cards show them:
 * every listing walks the vault's links, so N cards on a note cost one listing, not N. Only the
 * newest revision's listing is kept per vault. A card whose file the kept listing lacks (a file
 * just added, which changes no revision) asks once more, once per path and revision.
 */
interface Listing {
  readonly revision: number;
  readonly listed: Promise<readonly AttachmentInfo[]>;
  /** The paths already looked up in this revision's listings. */
  readonly asked: Set<NotePath>;
}

const listings = new WeakMap<CoreApi, Map<VaultId, Listing>>();

function listAttachmentsAt(core: CoreApi, vault: VaultId, revision: number, path: NotePath): Promise<readonly AttachmentInfo[]> {
  let byVault = listings.get(core);
  if (byVault === undefined) {
    byVault = new Map();
    listings.set(core, byVault);
  }
  const cache = byVault;
  const fresh = (asked: Set<NotePath>): Promise<readonly AttachmentInfo[]> => {
    const listed = core.listAttachments(vault);
    const entry = { revision, listed, asked };
    cache.set(vault, entry);
    // A failed listing is not kept: the next card asks again.
    listed.catch(() => {
      if (cache.get(vault) === entry) cache.delete(vault);
    });
    return listed;
  };
  const kept = cache.get(vault);
  if (kept?.revision !== revision) return fresh(new Set([path]));
  if (kept.asked.has(path)) return kept.listed;
  kept.asked.add(path);
  return kept.listed.then((list) => {
    if (list.some((a) => a.path === path)) return list;
    // Not kept once a newer revision's listing replaced this one.
    return cache.get(vault)?.revision === revision ? fresh(kept.asked) : core.listAttachments(vault);
  });
}

/**
 * Any other file: icon, name and size; a click opens it (R-3.6.36). The size comes from the
 * vault's whole listing, not the note's, so a file just added shows its size before the note
 * that links it is saved; it follows the vault's `revision`.
 */
export function FileCard({ vault, path, revision = 0 }: { readonly vault: VaultId; readonly path: NotePath; readonly revision?: number }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const openAttachment = useOpenAttachment(vault);
  const name = fileNameOf(path);
  const listed = useLoad(() => listAttachmentsAt(core, vault, revision, path), [core, vault, revision, path]);
  const size = listed.status === "ready" ? listed.value.find((a) => a.path === path)?.size : undefined;
  return (
    <button
      type="button"
      className="attachment-card"
      aria-label={t("attach.open", { name })}
      onClick={() => {
        openAttachment(path);
      }}
    >
      <span className="attachment-card__preview">
        <FileIcon />
      </span>
      <span className="attachment-card__text">
        <span className="attachment-card__name">{name}</span>
        {size !== undefined && <span className="attachment-card__detail">{formatSize(intl, size)}</span>}
      </span>
    </button>
  );
}

/** An embedded image: the file's bytes through a blob: URL, never inlined (R-3.6.36). */
export function ImageEmbed({ vault, path, alt, revision = 0 }: { readonly vault: VaultId; readonly path: NotePath; readonly alt: string; readonly revision?: number }) {
  const url = useFileUrl(vault, path, revision);
  const [broken, setBroken] = useState(false);
  // What the platform can't decode, or can't read, is shown as a file card.
  if (broken || url.status === "error") return <FileCard vault={vault} path={path} revision={revision} />;
  if (url.status === "loading") return <span className="attachment-image attachment-image--loading" />;
  return (
    <img
      className="attachment-image"
      src={url.value}
      alt={alt}
      onError={() => {
        setBroken(true);
      }}
    />
  );
}

/** An embed whose target the core doesn't find in the vault. */
function MissingFile({ name }: { readonly name: string }) {
  const t = useT();
  return <span className="attachment-card attachment-card--missing">{t("attach.missing", { name })}</span>;
}

/** The address as an http(s) URL, or null when it is anything else. */
function webUrl(url: string): URL | null {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" || parsed.protocol === "http:" ? parsed : null;
  } catch {
    return null;
  }
}

/**
 * The remote images loaded in one open note (R-3.6.36): by address, the image's bytes (desktop,
 * fetched by the shell) or `direct` (web, the page loads the address). Kept by the note's editor
 * while the note is open, so an image stays loaded when its widget is drawn again (the cursor
 * passing its line); forgotten when the note closes, never stored.
 */
export type RemoteLoads = Map<string, Blob | "direct">;

/**
 * A remote image (`![alt](https://…)`): never loaded on its own (R-3.6.36). An `https` address
 * gets "Load image from <host>", which loads and shows it; the placeholder links to the image (an
 * http(s) address only; anything else is its text).
 */
export function RemoteImage({ url, alt, loads: given }: { readonly url: string; readonly alt: string; readonly loads?: RemoteLoads | undefined }) {
  const t = useT();
  const [own] = useState<RemoteLoads>(() => new Map());
  const loads = given ?? own;
  const inPrint = useContext(InPrint);
  const platform = usePlatform();
  const parsed = webUrl(url);
  const host = parsed === null ? url : parsed.host;
  const [loaded, setLoaded] = useState<Blob | "direct" | null>(() => loads.get(url) ?? null);
  const [status, setStatus] = useState<"idle" | "loading" | "failed">("idle");
  const load = () => {
    if (parsed === null) return;
    const loader = platform.loadRemoteImage;
    if (loader === undefined) {
      loads.set(url, "direct");
      setStatus("idle");
      setLoaded("direct");
      return;
    }
    setStatus("loading");
    loader(parsed.href).then(
      (blob) => {
        loads.set(url, blob);
        setStatus("idle");
        setLoaded(blob);
      },
      () => {
        setStatus("failed");
      },
    );
  };
  const failed = () => {
    loads.delete(url);
    setLoaded(null);
    setStatus("failed");
  };
  if (loaded !== null && parsed !== null && status !== "failed")
    return loaded === "direct" ? (
      <img className="attachment-image" src={parsed.href} alt={alt} referrerPolicy="no-referrer" onError={failed} />
    ) : (
      <BlobImage blob={loaded} alt={alt} onError={failed} />
    );
  const label = t(status === "failed" ? "attach.remoteFailed" : "attach.remote", { host });
  return (
    <span className="attachment-card attachment-card--remote">
      {parsed !== null ? (
        <a href={parsed.href} target="_blank" rel="noopener noreferrer" title={parsed.href}>
          {label}
        </a>
      ) : (
        label
      )}
      {parsed?.protocol === "https:" && !inPrint && (
        <button type="button" className="button attachment-card__load" disabled={status === "loading"} onClick={load}>
          {t("attach.remoteLoad", { host })}
        </button>
      )}
    </span>
  );
}

/** An image of `blob`, from a `blob:` URL made for it and revoked when it goes. */
function BlobImage({ blob, alt, onError }: { readonly blob: Blob; readonly alt: string; readonly onError: () => void }) {
  const image = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const objectUrl = URL.createObjectURL(blob);
    if (image.current !== null) image.current.src = objectUrl;
    return () => {
      URL.revokeObjectURL(objectUrl);
    };
  }, [blob]);
  return <img ref={image} className="attachment-image" alt={alt} referrerPolicy="no-referrer" onError={onError} />;
}

/** An embed of a file that is not a note: resolved by the core, then shown by its kind. */
export function AttachmentEmbed({
  vault,
  from,
  link,
  alt,
  onOpenPdf,
  revision = 0,
  remote,
}: {
  readonly vault: VaultId;
  readonly from: NotePath;
  readonly link: LinkRef;
  /** The link text, or the file name when it has none. */
  readonly alt: string;
  readonly onOpenPdf: (path: NotePath) => void;
  /** The vault's revision: an embed whose file is missing looks again when it moves on. */
  readonly revision?: number;
  /** The remote images loaded in this note while it is open (its own, when not given). */
  readonly remote?: RemoteLoads;
}) {
  if (link.kind === "external") return <RemoteImage url={link.target} alt={alt} loads={remote} />;
  return <FileEmbed vault={vault} from={from} link={link} alt={alt} onOpenPdf={onOpenPdf} revision={revision} />;
}

/** An embed of a file in the vault. */
function FileEmbed({
  vault,
  from,
  link,
  alt,
  onOpenPdf,
  revision,
}: {
  readonly vault: VaultId;
  readonly from: NotePath;
  readonly link: LinkRef;
  readonly alt: string;
  readonly onOpenPdf: (path: NotePath) => void;
  readonly revision: number;
}) {
  const core = useCore();
  const attempt = useAttempt(revision);
  const resolved = useLoad(() => core.resolveLink(vault, from, link), [core, vault, from, link.kind, link.syntax, link.target, attempt.at]);
  const target = resolved.status === "ready" ? resolved.value : null;
  attempt.retryIf(resolved.status !== "loading" && (target === null || !("file" in target)));
  if (resolved.status === "loading") return <span className="attachment-image attachment-image--loading" />;
  if (target === null || !("file" in target)) return <MissingFile name={fileNameOf(link.target)} />;
  const path = target.file;
  switch (kindOf(path)) {
    case "image":
      return <ImageEmbed vault={vault} path={path} alt={alt} revision={revision} />;
    case "pdf":
      return <PdfCard vault={vault} path={path} onOpen={onOpenPdf} />;
    case "other":
      return <FileCard vault={vault} path={path} revision={revision} />;
  }
}

/** A task's attachments in its detail panel (R-3.6.39): each opens as its card would. */
export function AttachmentList({ vault, paths, onOpenPdf }: { readonly vault: VaultId; readonly paths: readonly NotePath[]; readonly onOpenPdf: (path: NotePath) => void }) {
  const t = useT();
  const openAttachment = useOpenAttachment(vault);
  return (
    <ul className="mini-list">
      {paths.map((path) => (
        <li key={path}>
          <button
            type="button"
            className="link-button"
            aria-label={t("attach.open", { name: fileNameOf(path) })}
            onClick={() => {
              if (kindOf(path) === "pdf") onOpenPdf(path);
              else openAttachment(path);
            }}
          >
            {fileNameOf(path)}
          </button>
          <span className="list__detail">{path}</span>
        </li>
      ))}
    </ul>
  );
}
