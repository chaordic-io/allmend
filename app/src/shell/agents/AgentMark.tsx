// SPDX-License-Identifier: AGPL-3.0-or-later
import type { AgentColor } from "../../core/types";
import { useT } from "../../i18n/useT";

/** The agent mark's drawing (R-3.6.68), the same on rows, cards, the Changes feed and the sidebar. */
export function AgentGlyph({ className }: { readonly className?: string } = {}) {
  return (
    <svg className={className} viewBox="0 0 24 24" aria-hidden="true">
      <rect x="5" y="8" width="14" height="11" rx="3" />
      <path d="M12 4v4M9 13h.01M15 13h.01M9.5 16h5" />
    </svg>
  );
}

/**
 * An agent's mark on its colour (R-3.6.82, §Q3 (a)): never initials, never the only cue (the name
 * and "agent" are beside it), named "Agent <name>" for assistive technology unless `decorative`
 * (when the name is right beside it already).
 */
export function AgentMark({
  name,
  color,
  large = false,
  decorative = false,
}: {
  readonly name: string;
  readonly color: AgentColor | null;
  readonly large?: boolean;
  readonly decorative?: boolean;
}) {
  const t = useT();
  const className = `avatar avatar--agent agent-mark${color === null ? "" : ` agent-mark--${color}`}${large ? " agent-mark--large" : ""}`;
  return decorative ? (
    <span className={className} aria-hidden="true">
      <AgentGlyph />
    </span>
  ) : (
    <span className={className} role="img" aria-label={t("agent.mark", { name })} title={t("agent.mark", { name })}>
      <AgentGlyph />
    </span>
  );
}
