/** Opens `hash` (a route from `formatHash`) in the address, as following a link does. */
export function go(hash: string): void {
  window.location.hash = hash;
}
