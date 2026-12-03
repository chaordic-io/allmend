// SPDX-License-Identifier: AGPL-3.0-or-later
import type { ReactNode } from "react";

/** `alert` announces the body to screen readers when it is a warning rather than a hint. */
export function EmptyState({ title, body, alert = false, children }: { readonly title: string; readonly body: string; readonly alert?: boolean; readonly children?: ReactNode }) {
  return (
    <div className="empty-state">
      <svg className="empty-state__art" viewBox="0 0 64 64" aria-hidden="true">
        <rect x="12" y="10" width="40" height="44" rx="6" />
        <path d="M22 26h20M22 34h20M22 42h12" />
      </svg>
      <h2 className="empty-state__title">{title}</h2>
      <p className="empty-state__body" role={alert ? "alert" : undefined}>
        {body}
      </p>
      {children}
    </div>
  );
}
