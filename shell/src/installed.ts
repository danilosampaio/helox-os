import { AppWindow } from "lucide-react";
import { useEffect, useState } from "react";

import type { App } from "./apps";
import { bridge } from "./system";
import { guessIcon, type Names } from "./appicon";

/** `picture`: the file of its own icon, of a site installed as an app in Firefox. */
type Entry = { id: string; name: string; binary: string; picture?: string };

/** The names programs are known by and the icon of each (a script, not fetched data: a page read from a
 *  file may not fetch another file), loaded once the first installed app is seen. */
let names: Promise<Names | null> | null = null;
const loadNames = () =>
  (names ??= new Promise((done) => {
    const script = document.createElement("script");
    script.src = "icons/fluent-linux-names.js";
    script.onload = () => done((window as unknown as { __heloxAppIcons?: Names }).__heloxAppIcons ?? null);
    script.onerror = () => done(null);
    document.head.append(script);
  }));

/**
 * The apps that packages installed, as the dock and the app list show them after the desktop's own: what
 * the bridge finds in /usr/share/ui/apps (Redox's own list of programs with a window), asked for again
 * every few seconds, so that `pkg install` in a terminal brings an app here without a new sign-in, and
 * `pkg remove` takes it away. After them, the sites installed as apps in Firefox.
 */
export function useInstalledApps(): App[] {
  const [apps, setApps] = useState<App[]>([]);
  useEffect(() => {
    let last = "";
    const look = () =>
      void bridge.call<Entry[]>("apps.installed").then(
        async (entries) => {
          const now = JSON.stringify(entries);
          if (now === last) return;
          last = now;
          const known = entries.length ? await loadNames() : null;
          setApps(entries.map((entry) => ({ id: `installed:${entry.id}`, title: entry.name, url: "", entry: entry.id, width: 0, height: 0, Icon: AppWindow, icon: guessIcon(entry.name, entry.binary, known), own: entry.picture, permissions: [] })));
        },
        () => undefined,
      );
    look();
    const again = setInterval(look, 6000);
    return () => clearInterval(again);
  }, []);
  return apps;
}
