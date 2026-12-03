// SPDX-License-Identifier: AGPL-3.0-or-later
import { createContext, use, type ReactNode } from "react";
import type { PlatformApi } from "./api";

const PlatformContext = createContext<PlatformApi | null>(null);

export function PlatformProvider({ platform, children }: { readonly platform: PlatformApi; readonly children: ReactNode }) {
  return <PlatformContext value={platform}>{children}</PlatformContext>;
}

export function usePlatform(): PlatformApi {
  const platform = use(PlatformContext);
  if (platform === null) throw new Error("usePlatform outside PlatformProvider");
  return platform;
}
