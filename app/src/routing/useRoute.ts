// SPDX-License-Identifier: AGPL-3.0-or-later
import { useCallback, useSyncExternalStore } from "react";
import { DEFAULT_ROUTE, formatHash, parseHash, type Route } from "./routes";

/** Fired when the app replaces the address itself: `replaceState` fires no `hashchange`. */
export const ROUTE_REPLACED = "allmend:route-replaced";

function subscribe(onChange: () => void): () => void {
  window.addEventListener("hashchange", onChange);
  window.addEventListener(ROUTE_REPLACED, onChange);
  return () => {
    window.removeEventListener("hashchange", onChange);
    window.removeEventListener(ROUTE_REPLACED, onChange);
  };
}

/**
 * Puts `route` in the address without a history entry (the search page's field, R-3.6.55), and
 * tells every `useRoute`, so the route they hand on is the address's.
 */
export function replaceRoute(route: Route): void {
  const hash = formatHash(route);
  if (window.location.hash === hash) return;
  window.history.replaceState(window.history.state, "", hash);
  window.dispatchEvent(new Event(ROUTE_REPLACED));
}

const getHash = () => window.location.hash;

/** The current route, following the URL hash; an unknown hash shows the default route. */
export function useRoute(): { route: Route; navigate: (route: Route) => void } {
  const hash = useSyncExternalStore(subscribe, getHash);
  const navigate = useCallback((route: Route) => {
    window.location.hash = formatHash(route);
  }, []);
  return { route: parseHash(hash) ?? DEFAULT_ROUTE, navigate };
}
