// Live preview hooks that draw nothing, for tests of what the preview decorates.
import type { LivePreviewHooks } from "../shell/editor/livePreview";

export const NO_HOOKS: LivePreviewHooks = {
  onToggleTask: () => undefined,
  chipLabel: () => "",
  checkboxLabel: () => "",
  renderQuery: () => () => undefined,
  renderEmbed: () => () => undefined,
  renderDiagram: () => () => undefined,
  codeLabels: { language: "Code language", plain: "Plain text" },
  onOpenLink: () => undefined,
};
