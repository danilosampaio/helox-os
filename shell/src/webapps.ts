import { AppWindow } from "lucide-react";
import { useSyncExternalStore } from "react";

import { APPS, type App } from "./apps";
import { bridge } from "./system";

// Sites kept as apps: each opens in a window of its own, from the dock or the app list, like any other.
// They are a list in a file of the person signed in, `.config/helox/webapps.json` in their home folder.
type WebApp = { id: string; name: string; url: string };

let kept: WebApp[] = [];
let all: App[] = APPS;
let file: string | null = null;
const watchers = new Set<() => void>();

function changed(next: WebApp[]) {
  kept = next;
  all = [...APPS, ...kept.map((site): App => ({ id: `web:${site.id}`, title: site.name, url: "", width: 900, height: 600, Icon: AppWindow, permissions: [], site: site.url }))];
  for (const watcher of watchers) watcher();
}

/** Every app there is: the desktop's own, then the sites kept as apps. */
export const useApps = () =>
  useSyncExternalStore(
    (watcher) => {
      watchers.add(watcher);
      return () => watchers.delete(watcher);
    },
    () => all,
  );

/** Reads the list, once, when the desktop comes up. No file yet means no sites kept yet. */
export async function loadWebApps() {
  try {
    const { home } = await bridge.call<{ home: string | null }>("sys.info");
    if (!home) return;
    file = `${home}/.config/helox/webapps.json`;
    const { text } = await bridge.call<{ text: string }>("fs.read", { path: file });
    const list = JSON.parse(text) as WebApp[];
    if (Array.isArray(list)) changed(list.filter((site) => typeof site?.id === "string" && typeof site.name === "string" && /^https?:\/\//.test(site.url)));
  } catch {
    // Nothing kept, or no link to the system: the desktop's own apps are all there is.
  }
}

async function save() {
  if (!file) throw { code: "unavailable", message: "no home folder to keep the list in" };
  const folder = file.slice(0, file.lastIndexOf("/"));
  // The folders may be there already: only the writing of the file has to succeed.
  await bridge.call("fs.mkdir", { path: folder.slice(0, folder.lastIndexOf("/")) }).catch(() => undefined);
  await bridge.call("fs.mkdir", { path: folder }).catch(() => undefined);
  await bridge.call("fs.write", { path: file, text: JSON.stringify(kept, null, 2) + "\n" });
}

export async function keepWebApp(name: string, url: string) {
  changed([...kept, { id: Date.now().toString(36), name: name.trim().slice(0, 40) || new URL(url).hostname, url }]);
  await save();
}

export async function dropWebApp(app: App) {
  changed(kept.filter((site) => `web:${site.id}` !== app.id));
  await save();
}
