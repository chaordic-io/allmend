// SPDX-License-Identifier: AGPL-3.0-or-later
// Stands in for `elkjs` (EPL-2.0 or GPL-3.0), which Mermaid loads only for its optional ELK layout:
// that licence is not on the allow list (deny.toml), so the app ships without it (R-3.6.48). A
// diagram that asks for the ELK layout gets this error, which the editor shows in the UI's
// language (`diagram.elkUnavailable`); the default layout always works.

/** The name `ElkUnavailableError` carries, by which the editor knows it. */
export const ELK_UNAVAILABLE = "ElkUnavailableError";

/** Why a diagram that asks for the ELK layout can't be drawn. */
export class ElkUnavailableError extends Error {
  constructor() {
    super("The ELK layout is not available");
    this.name = ELK_UNAVAILABLE;
  }
}

export default class ElkUnavailable {
  layout(): Promise<never> {
    return Promise.reject(new ElkUnavailableError());
  }
}
