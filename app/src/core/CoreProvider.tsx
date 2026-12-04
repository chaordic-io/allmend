// SPDX-License-Identifier: AGPL-3.0-or-later
import { createContext, use, useMemo, type ReactNode } from "react";
import type { CoreApi } from "./api";
import { shareReads } from "./sharedReads";

const CoreContext = createContext<CoreApi | null>(null);

/** Gives the app `core`, its reads shared while in flight (./sharedReads.ts, R-3.6.154). */
export function CoreProvider({ core, children }: { readonly core: CoreApi; readonly children: ReactNode }) {
  const shared = useMemo(() => shareReads(core), [core]);
  return <CoreContext value={shared}>{children}</CoreContext>;
}

export function useCore(): CoreApi {
  const core = use(CoreContext);
  if (core === null) throw new Error("useCore outside CoreProvider");
  return core;
}
