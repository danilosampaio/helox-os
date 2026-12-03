import { useSyncExternalStore } from "react";

// Short notices from the desktop or an app, shown for a few seconds at the top right.
export type Toast = { id: number; text: string };

let shown: Toast[] = [];
let nextId = 1;
const watchers = new Set<() => void>();
const changed = (next: Toast[]) => {
  shown = next;
  for (const watcher of watchers) watcher();
};

/** Shows a notice. Never more than four at once: the oldest gives way. */
export function notify(text: string) {
  const id = nextId++;
  changed([...shown, { id, text: text.slice(0, 200) }].slice(-4));
  setTimeout(() => dismiss(id), 6000);
}

export const dismiss = (id: number) => changed(shown.filter((toast) => toast.id !== id));

export const useToasts = () =>
  useSyncExternalStore(
    (watcher) => {
      watchers.add(watcher);
      return () => watchers.delete(watcher);
    },
    () => shown,
  );
