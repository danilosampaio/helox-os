import { useEffect, useSyncExternalStore } from "react";

// Whether something of the desktop's own is open over the windows: a menu, a panel. The windows of the
// other programs are over the desktop's page and would hide it, so the page comes in front meanwhile.
let open = 0;
const watchers = new Set<() => void>();
const changed = (by: number) => {
  open += by;
  for (const watcher of watchers) watcher();
};

/** Says that something is open over the windows, for as long as `is` holds. */
export function useVeil(is: boolean) {
  useEffect(() => {
    if (!is) return;
    changed(1);
    return () => changed(-1);
  }, [is]);
}

export const useVeiled = () =>
  useSyncExternalStore(
    (watcher) => {
      watchers.add(watcher);
      return () => watchers.delete(watcher);
    },
    () => open > 0,
  );
