import { Activity, FilePen, Folder, Globe, HardDriveDownload, Info, Settings, SquareTerminal, type LucideIcon } from "lucide-react";

import { language, t, timeZone } from "./messages";

/** What an app may ask of the system through the shell. Anything not listed is refused. */
export type Permission = "settings" | "system" | "install";

export type App = {
  id: string;
  title: string;
  /** The program's own name, where the title is not it: the app list finds the app by it too. */
  program?: string;
  /** The page of the app, for one of the desktop's own; none for a program of the system. */
  url: string;
  /** An app that is a program of the system, in a window of its own over the desktop, and not a page:
   *  the name the session starts it by. */
  native?: string;
  width: number;
  height: number;
  Icon: LucideIcon;
  /** Its icon in the dock, by name: `fluent-linux/NAME` of the set in static/icons/fluent-linux/ (see
   *  fluentlinux.ts), a plain name of static/icons/fluent/. A person can choose another (see icons.ts). */
  icon: string;
  /** An app that a package installed: the name of its entry in /usr/share/ui/apps, by which the
   *  session starts it (see installed.ts). */
  entry?: string;
  /** The icon the app's own package installs, where the dock should show that and not one of its set:
   *  Firefox's, which is the one this build of Firefox carries (the fox is Mozilla's mark, for its own
   *  builds only), and that of a site installed as an app. */
  own?: string;
  permissions: Permission[];
  /** Only offered while the system runs from a live image, as from a USB stick. */
  live?: boolean;
};

// Each of the desktop's own apps is a page of its own, in a window of its own (framed in one of the
// desktop's, in an ordinary browser): nothing of it runs in the shell's document.
const page = (id: string) => `apps/${id}/index.html?lang=${language}${timeZone ? `&tz=${encodeURIComponent(timeZone)}` : ""}`;

export const APPS: App[] = [
  { id: "files", title: t.apps.files, url: "", program: "COSMIC Files", native: "files", width: 0, height: 0, Icon: Folder, icon: "fluent-linux/file-manager", permissions: [] },
  { id: "terminal", title: t.apps.terminal, url: "", program: "COSMIC Terminal", native: "terminal", width: 0, height: 0, Icon: SquareTerminal, icon: "fluent-linux/terminal", permissions: [] },
  { id: "editor", title: t.apps.editor, url: "", program: "COSMIC Edit", native: "editor", width: 0, height: 0, Icon: FilePen, icon: "fluent-linux/text-editor", permissions: [] },
  { id: "browser", title: t.apps.browser, url: "", program: "Firefox", native: "browser", width: 0, height: 0, Icon: Globe, icon: "fluent-linux/web-browser", own: "/usr/lib/firefox/browser/chrome/icons/default/default128.png", permissions: [] },
  { id: "settings", title: t.apps.settings, url: page("settings"), width: 600, height: 540, Icon: Settings, icon: "fluent-linux/preferences-system", permissions: ["settings"] },
  { id: "monitor", title: t.apps.monitor, url: page("monitor"), width: 620, height: 460, Icon: Activity, icon: "fluent-linux/utilities-system-monitor", permissions: ["system"] },
  { id: "installer", title: t.apps.installer, url: page("installer"), width: 640, height: 560, Icon: HardDriveDownload, icon: "fluent-linux/gnome-software", permissions: ["install"], live: true },
  { id: "about", title: t.apps.about, url: page("about"), width: 400, height: 280, Icon: Info, icon: "fluent-linux/userinfo", permissions: [] },
];
