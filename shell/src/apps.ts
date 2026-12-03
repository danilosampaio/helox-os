import { Activity, FilePen, Folder, Globe, HardDriveDownload, Image, Info, Settings, SquareTerminal, type LucideIcon } from "lucide-react";

import { language, t, timeZone } from "./messages";

/** What an app may ask of the system through the shell. Anything not listed is refused. */
export type Permission = "files" | "terminal" | "settings" | "system" | "install";

export type App = {
  /** The desktop's own apps have fixed names; a site kept as an app has "web:" and a name made for it. */
  id: string;
  title: string;
  /** The page of the app. The web browser has none: the desktop draws its window and the sites are shown in it. */
  url: string;
  width: number;
  height: number;
  Icon: LucideIcon;
  permissions: Permission[];
  /** A site kept as an app: its address. Its window is the web browser's, opened there. */
  site?: string;
  /** Opened for a file by another app, and of no use by itself: not in the dock nor in the app list. */
  hidden?: boolean;
  /** Only offered while the system runs from a live image, as from a USB stick. */
  live?: boolean;
};

// Each app is a page of its own, shown inside a window: nothing of it runs in the shell's document.
const page = (id: string) => `apps/${id}/index.html?lang=${language}${timeZone ? `&tz=${encodeURIComponent(timeZone)}` : ""}`;

export const APPS: App[] = [
  { id: "files", title: t.apps.files, url: page("files"), width: 640, height: 420, Icon: Folder, permissions: ["files"] },
  { id: "terminal", title: t.apps.terminal, url: page("terminal"), width: 660, height: 400, Icon: SquareTerminal, permissions: ["terminal"] },
  { id: "editor", title: t.apps.editor, url: page("editor"), width: 620, height: 440, Icon: FilePen, permissions: ["files"] },
  { id: "browser", title: t.apps.browser, url: "", width: 900, height: 600, Icon: Globe, permissions: [] },
  { id: "settings", title: t.apps.settings, url: page("settings"), width: 600, height: 540, Icon: Settings, permissions: ["settings"] },
  { id: "monitor", title: t.apps.monitor, url: page("monitor"), width: 620, height: 460, Icon: Activity, permissions: ["system"] },
  { id: "viewer", title: t.apps.viewer, url: page("viewer"), width: 720, height: 520, Icon: Image, permissions: ["files"], hidden: true },
  { id: "installer", title: t.apps.installer, url: page("installer"), width: 640, height: 560, Icon: HardDriveDownload, permissions: ["install"], live: true },
  { id: "about", title: t.apps.about, url: page("about"), width: 400, height: 280, Icon: Info, permissions: [] },
];
