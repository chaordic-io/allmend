// SPDX-License-Identifier: AGPL-3.0-or-later
import type { LinkSpecData } from "../shell/editor/linkChips";
// Live preview hooks that draw nothing, for tests of what the preview decorates.
import type { LivePreviewHooks } from "../shell/editor/livePreview";

export const NO_HOOKS: LivePreviewHooks = {
  onToggleTask: () => undefined,
  chipLabel: () => "",
  checkboxLabel: () => "",
  renderQuery: () => () => undefined,
  renderStats: () => () => undefined,
  renderEmbed: () => () => undefined,
  renderNoteEmbed: () => () => undefined,
  renderDiagram: () => () => undefined,
  renderMath: () => () => undefined,
  codeLabels: { language: "Code language", plain: "Plain text" },
  onOpenLink: () => undefined,
  chipView: (spec: LinkSpecData) => ({ kind: "note" as const, text: spec.text ?? spec.link.target, check: null, marks: [], label: spec.link.target }),
};
