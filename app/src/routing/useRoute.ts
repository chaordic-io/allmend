import { useCallback, useSyncExternalStore } from "react";
import { DEFAULT_ROUTE, formatHash, parseHash, type Route } from "./routes";

function subscribe(onChange: () => void): () => void {
  window.addEventListener("hashchange", onChange);
  return () => {
    window.removeEventListener("hashchange", onChange);
  };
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
