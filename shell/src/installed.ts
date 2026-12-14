import { AppWindow } from "lucide-react";
import { useEffect, useState } from "react";

import type { App } from "./apps";
import { bridge } from "./system";
import { guessIcon } from "./appicon";

type Entry = { id: string; name: string; binary: string };

const guess = (entry: Entry) => guessIcon(entry.name, entry.binary);

/**
 * The apps that packages installed, as the dock and the app list show them after the desktop's own: what
 * the bridge finds in /usr/share/ui/apps (Redox's own list of programs with a window), asked for again
 * every few seconds, so that `pkg install` in a terminal brings an app here without a new sign-in, and
 * `pkg remove` takes it away.
 */
export function useInstalledApps(): App[] {
  const [apps, setApps] = useState<App[]>([]);
  useEffect(() => {
    let last = "";
    const look = () =>
      void bridge.call<Entry[]>("apps.installed").then(
        (entries) => {
          const now = JSON.stringify(entries);
          if (now === last) return;
          last = now;
          setApps(entries.map((entry) => ({ id: `installed:${entry.id}`, title: entry.name, url: "", entry: entry.id, width: 0, height: 0, Icon: AppWindow, icon: guess(entry), permissions: [] })));
        },
        () => undefined,
      );
    look();
    const again = setInterval(look, 6000);
    return () => clearInterval(again);
  }, []);
  return apps;
}
