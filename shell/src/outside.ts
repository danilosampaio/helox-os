// The windows that are not drawn by the desktop's page: those of the apps that are programs of their own
// (the file manager, the terminal, the text editor), and those the window program opens for the pages of
// the desktop's own apps (Settings, the System monitor...). Orbital says which there are, of either kind.

import { useSyncExternalStore } from "react";

import type { App } from "./apps";
import type { AppMessage } from "./broker";
import { program } from "./program";
import { broker } from "./system";

/** `maximized`: as large as it goes, and then without a title bar of Orbital's (the strip has its buttons).
 *  `ownButtons`: it is, and draws a bar of its own with its own buttons (the COSMIC apps): the strip shows none.
 *  `seeThrough`: it is, and lets what is behind it show (the terminal): the desktop under it is still in sight. */
export type OutsideWindow = { id: number; title: string; focused: boolean; hidden: boolean; maximized: boolean; ownButtons: boolean; seeThrough: boolean };
/** A window opened for the page of one of the desktop's apps, by the number it was asked for under. */
type Opened = { app: App; title: string };

// Both are replaced, never changed in place: whoever shows them is told by their being another object.
let windows: readonly OutsideWindow[] = [];
let opened: ReadonlyMap<number, Opened> = new Map();
let nextId = 1;

const watchers = new Set<() => void>();
const watch = (watcher: () => void) => {
  watchers.add(watcher);
  return () => watchers.delete(watcher);
};
const changed = () => {
  for (const watcher of watchers) watcher();
};

/** Every window outside the page, the one with the keyboard first and the others as they last had it. */
export const useOutsideWindows = () => useSyncExternalStore(watch, () => windows);
/** The desktop's own apps that have a window outside the page. */
export const useOpenedApps = () => useSyncExternalStore(watch, () => opened);

const hooks = window as unknown as {
  __webdeskWindows: (lines: string) => void;
  __webdeskApp: (id: number, text: string) => void;
  __webdeskAppClosed: (id: number) => void;
};

// A line for each window: its number, whether it has the keyboard, how it stands (1 hidden; 2 as large as
// it goes, 3 the same with its own bar; 4 and 5 are 2 and 3 for a window one can see through), its title.
hooks.__webdeskWindows = (lines) => {
  windows = lines
    .split("\n")
    .filter(Boolean)
    .map((line) => {
      const [id, focused, stands, ...title] = line.split("\t");
      return { id: Number(id), focused: focused === "1", hidden: stands === "1", maximized: stands === "2" || stands === "3" || stands === "4" || stands === "5", ownButtons: stands === "3" || stands === "5", seeThrough: stands === "4" || stands === "5", title: title.join(" ") };
    })
    // The window program's own helpers have windows too, with no name: not a person's windows.
    .filter((win) => win.title !== "");
  changed();
};

hooks.__webdeskApp = (id, text) => {
  const window = opened.get(id);
  if (!window) return;
  let message: AppMessage;
  try {
    message = JSON.parse(text) as AppMessage;
  } catch {
    return;
  }
  const name = (title: string) => {
    const full = title ? `${title} · ${window.app.title}` : window.app.title;
    opened = new Map(opened).set(id, { app: window.app, title: full });
    program.title(id, full);
    changed();
  };
  void broker.answer(window.app, message, (body) => program.say(id, JSON.stringify(body)), name);
};

hooks.__webdeskAppClosed = (id) => {
  const left = new Map(opened);
  if (!left.delete(id)) return;
  opened = left;
  changed();
};

/** Opens the page of one of the desktop's apps in a window of its own, or brings up the one it already has. */
export function openApp(app: App) {
  for (const window of opened.values()) {
    if (window.app.id !== app.id) continue;
    const there = windows.find((win) => win.title === window.title);
    if (there) program.window(there.id, "focus");
    return;
  }
  const id = nextId++;
  opened = new Map(opened).set(id, { app, title: app.title });
  program.app(id, app.width, app.height, new URL(app.url, location.href).href);
  program.title(id, app.title);
  changed();
}
