import { useEffect, useSyncExternalStore } from "react";

// Whether something of the desktop's own is open over the windows: a menu, a panel. The windows of the
// other programs are over the desktop's page and would hide it, so it is drawn over them meanwhile
// (see App.tsx).
let open = 0;
const watchers = new Set<() => void>();
const changed = (by: number) => {
  open += by;
  for (const watcher of watchers) watcher();
};

/** Says that something is open over the windows, for as long as `is` holds. `close` shuts it when the
 *  person turns to another program's window: that click falls there, and the page sees none of it. */
export function useVeil(is: boolean, close: () => void) {
  useEffect(() => {
    if (!is) return;
    changed(1);
    addEventListener("blur", close);
    return () => {
      removeEventListener("blur", close);
      changed(-1);
    };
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
