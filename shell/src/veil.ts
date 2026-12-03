import { useEffect, useSyncExternalStore } from "react";

// Whether something of the desktop's own is open over the windows: a menu, a panel. A site of the web
// browser, which the window program draws over the page, would hide it, so sites step aside meanwhile.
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
