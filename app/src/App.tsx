// SPDX-License-Identifier: AGPL-3.0-or-later
import type { CoreApi } from "./core/api";
import { CoreProvider } from "./core/CoreProvider";
import { I18nProvider } from "./i18n/I18nProvider";
import type { PlatformApi } from "./platform/api";
import { PlatformProvider } from "./platform/PlatformProvider";
import { Shell } from "./shell/Shell";
import type { Platform } from "./shortcuts/keymap";
import { ThemeProvider } from "./theme/ThemeProvider";

export function App({
  core,
  platform,
  keyboard,
  languages,
}: {
  readonly core: CoreApi;
  readonly platform: PlatformApi;
  /** Which modifier the shortcuts use: Cmd on Apple platforms, Ctrl elsewhere. */
  readonly keyboard: Platform;
  readonly languages?: readonly string[];
}) {
  return (
    <I18nProvider {...(languages === undefined ? {} : { languages })}>
      <ThemeProvider>
        <CoreProvider core={core}>
          <PlatformProvider platform={platform}>
            <Shell platform={keyboard} />
          </PlatformProvider>
        </CoreProvider>
      </ThemeProvider>
    </I18nProvider>
  );
}
