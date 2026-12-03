// SPDX-License-Identifier: AGPL-3.0-or-later
// What the UI needs to know about an attachment from its vault path alone: how it is shown (an
// image, a PDF card or a file card, R-3.6.36), the MIME type its blob: URL carries, its name, its
// size as text, and the name a pasted image gets. Paths come from the core (resolveLink,
// addAttachment); the UI never builds one (E12).
import type { IntlShape } from "react-intl";

/** The core's limit for one added file (R-3.1.59, the server's `sync.max_blob_bytes`): 32 MiB. */
export const MAX_ATTACHMENT_BYTES = 32 * 1024 * 1024;

export type AttachmentKind = "image" | "pdf" | "other";

/**
 * Image types by extension. What the platform's web view can't decode (HEIC outside Safari, say)
 * falls back to a file card when the <img> fails to load.
 */
const IMAGE_TYPES: Readonly<Record<string, string>> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  // Shown only through <img> from a blob: URL, which runs no script and loads nothing (R-3.6.36).
  svg: "image/svg+xml",
  avif: "image/avif",
  bmp: "image/bmp",
  ico: "image/x-icon",
  heic: "image/heic",
  heif: "image/heif",
};

/** The extension of a path's last segment, lower case, without the dot ("" when it has none). */
export function extensionOf(path: string): string {
  const name = fileNameOf(path);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

/** Whether a vault path names a note (`.md`, any letter case), not another file (R-3.6.63). */
export function isNotePath(path: string): boolean {
  return path.toLowerCase().endsWith(".md");
}

/** The last segment of a vault path. */
export function fileNameOf(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

export function kindOf(path: string): AttachmentKind {
  const ext = extensionOf(path);
  if (ext in IMAGE_TYPES) return "image";
  return ext === "pdf" ? "pdf" : "other";
}

/** The type a blob: URL of the file carries: an SVG shows only as `image/svg+xml`. */
export function mimeOf(path: string): string {
  const ext = extensionOf(path);
  return IMAGE_TYPES[ext] ?? (ext === "pdf" ? "application/pdf" : "application/octet-stream");
}

/**
 * Whether an embed's target names a file that is not a note: it has an extension other than
 * `.md`. `![[Note]]` and `![[Note.md]]` embed notes, which stay links (no transclusion yet).
 */
export function isFileTarget(target: string): boolean {
  const ext = extensionOf(target.split("#")[0] ?? "");
  return ext !== "" && ext !== "md";
}

const UNITS = ["byte", "kilobyte", "megabyte", "gigabyte"] as const;

/**
 * A size for people, in the locale's number format: bytes below 1024, then kB, MB, GB in steps of
 * 1024 with at most one decimal (convention: the steps the 32 MiB limit is counted in).
 */
export function formatSize(intl: IntlShape, bytes: number): string {
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return intl.formatNumber(value, { style: "unit", unit: UNITS[unit] ?? "byte", unitDisplay: "short", maximumFractionDigits: unit === 0 ? 0 : 1 });
}

/** Characters no file name may hold on some platform (R-3.1.1); the core makes names portable too. */
const safe = (text: string, sep: string) => text.replace(/[\\/:*?"<>|]/g, sep).replace(/\p{Cc}/gu, sep);

/**
 * The date and time a pasted image is named after, written the locale's way with Intl and made
 * safe for a file name: separators that a path can't hold become `-` (date) or `.` (time).
 */
export function pastedStamp(locale: string, at: Date): { date: string; time: string } {
  const date = new Intl.DateTimeFormat(locale, { year: "numeric", month: "2-digit", day: "2-digit" }).format(at);
  const time = new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" }).format(at);
  const clean = (text: string, sep: string) => safe(text, sep).replace(/\s+/g, " ").trim();
  return { date: clean(date, "-"), time: clean(time, ".") };
}

/** The extension for an image type a paste carries (`png` when unknown). */
export function extensionForType(type: string): string {
  const found = Object.entries(IMAGE_TYPES).find(([, mime]) => mime === type);
  return found?.[0] ?? "png";
}

/**
 * Whether a pasted file needs a generated name: it has none, or it is an image named by the
 * browser rather than the user (`image.png`, what Chromium and WebKit call a pasted screenshot).
 */
export function needsPastedName(file: { readonly name: string; readonly type: string }): boolean {
  if (file.name === "") return true;
  return file.type.startsWith("image/") && /^image\.[a-z]+$/i.test(file.name);
}

/**
 * Whether a clipboard's text is only the pasted files' own names or paths, one per line: macOS
 * Finder puts a copied file's name next to it, Linux file managers its path or `file://` URI, and
 * Windows Explorer its path. Such a paste is files and no text, so it attaches the files
 * (R-3.6.38); any other text is pasted as text.
 */
export function namesOnlyText(text: string, fileNames: readonly string[]): boolean {
  const names = new Set(fileNames);
  return text
    .split(/\r\n|\r|\n/)
    .map((line) => line.trim())
    .filter((line) => line !== "")
    .every((line) => names.has(line) || names.has(lastSegment(line)));
}

/** The last segment of a path or `file://` URI, percent-decoded for a URI. */
function lastSegment(line: string): string {
  const segment = line.slice(Math.max(line.lastIndexOf("/"), line.lastIndexOf("\\")) + 1);
  if (!line.startsWith("file://")) return segment;
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}
