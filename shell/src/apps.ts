import { Activity, Folder, Info, NotebookPen, SquareTerminal, type LucideIcon } from "lucide-react";

import { language, t } from "./messages";

/** What an app may ask of the system through the shell. Anything not listed is refused. */
export type Permission = "files" | "terminal";

export type App = {
  id: "files" | "terminal" | "notes" | "probe" | "about";
  title: string;
  url: string;
  width: number;
  height: number;
  Icon: LucideIcon;
  permissions: Permission[];
};

// Each app is a page of its own, shown inside a window: nothing of it runs in the shell's document.
const page = (id: string) => `apps/${id}/index.html?lang=${language}`;

export const APPS: App[] = [
  { id: "files", title: t.apps.files, url: page("files"), width: 640, height: 420, Icon: Folder, permissions: ["files"] },
  { id: "terminal", title: t.apps.terminal, url: page("terminal"), width: 660, height: 400, Icon: SquareTerminal, permissions: ["terminal"] },
  { id: "notes", title: t.apps.notes, url: page("notes"), width: 420, height: 320, Icon: NotebookPen, permissions: [] },
  { id: "probe", title: t.apps.probe, url: page("probe"), width: 380, height: 300, Icon: Activity, permissions: [] },
  { id: "about", title: t.apps.about, url: page("about"), width: 400, height: 280, Icon: Info, permissions: [] },
];
