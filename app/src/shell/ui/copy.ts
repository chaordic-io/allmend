// SPDX-License-Identifier: AGPL-3.0-or-later
// Copying text to the clipboard, the one way every Copy button does it (review app-ui#6): a webview
// without the clipboard API, or one that refuses it, is a failure the caller says, never a throw.
import { useState } from "react";

/** Writes `text` to the clipboard; rejects where there is no clipboard or it refuses. */
export function copyText(text: string): Promise<void> {
  // The DOM types promise a clipboard, but a page outside a secure context has none.
  const clipboard = navigator.clipboard as Clipboard | undefined;
  return clipboard?.writeText(text) ?? Promise.reject(new Error("no clipboard"));
}

/** How the last copy went: none yet, copied, or failed (the text stays selectable). */
export type Copied = "no" | "yes" | "failed";

/** A Copy button's state and its click: copies `text` and says how it went. */
export function useCopy(text: string): { readonly copied: Copied; readonly copy: () => void } {
  const [copied, setCopied] = useState<Copied>("no");
  const copy = () => {
    copyText(text).then(
      () => {
        setCopied("yes");
      },
      () => {
        setCopied("failed");
      },
    );
  };
  return { copied, copy };
}
