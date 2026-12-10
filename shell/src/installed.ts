import { AppWindow } from "lucide-react";
import { useEffect, useState } from "react";

import type { App } from "./apps";
import { bridge } from "./system";

type Entry = { id: string; name: string; binary: string };

/** The icon of the set an installed app gets until a person chooses one: by what its name says of it,
 *  else the set's picture of apps. */
const GUESSES: [RegExp, string][] = [
  [/ball|putt|doom|quake|duke|craft|mario|game|chess|puzzle|tetris|2048|sm64|jazz|tafl|cube/i, "puzzle-piece"],
  [/periodic|chem|molecul|science/i, "molecule"],
  [/play|video|movie|ffmpeg|mpv/i, "video"],
  [/music|audio|sound|radio/i, "headphones"],
  [/image|photo|picture|view|paint|draw|gimp/i, "image"],
  [/edit|text|note|sodium|write/i, "document-edit"],
  [/term|shell|console/i, "code-block"],
  [/web|browser|surf|net/i, "globe"],
  [/mail/i, "mail"],
  [/chat|irc|talk/i, "chat"],
  [/calc|number|math/i, "number-symbol-square"],
  [/read|book|pdf|doc/i, "book-open"],
  [/file|folder|disk/i, "document-folder"],
  [/clock|time|calendar/i, "clock"],
  [/dos|emul|box|vm/i, "laptop"],
];

const guess = (entry: Entry) => GUESSES.find(([about]) => about.test(`${entry.name} ${entry.binary}`))?.[1] ?? "apps";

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
