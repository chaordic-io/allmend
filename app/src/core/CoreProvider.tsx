// SPDX-License-Identifier: AGPL-3.0-or-later
import { createContext, use, type ReactNode } from "react";
import type { CoreApi } from "./api";

const CoreContext = createContext<CoreApi | null>(null);

export function CoreProvider({ core, children }: { readonly core: CoreApi; readonly children: ReactNode }) {
  return <CoreContext value={core}>{children}</CoreContext>;
}

export function useCore(): CoreApi {
  const core = use(CoreContext);
  if (core === null) throw new Error("useCore outside CoreProvider");
  return core;
}
