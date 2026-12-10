// What the desktop asks of the window program (webdesk-view.c), which shows its page: windows for the
// pages of the desktop's own apps, the windows of every program as Orbital lists them, and a picture of
// the desktop. In an ordinary browser there is no such program.

/** Whether the window program is there: not in an ordinary browser, where the apps open in frames of the page. */
export const hasProgram = () => document.documentElement.dataset.webdeskWindows === "program";

function tell(...fields: (string | number)[]) {
  // Left in an attribute of the document for the window program's script to take, as requests to the bridge are.
  document.documentElement.setAttribute("data-webdesk-window-ask", fields.join("\t"));
  dispatchEvent(new Event("webdesk-window-ask"));
}

export const program = {
  /** A window of its own for the page of one of the desktop's apps (see outside.ts): opened, named, told
   *  what the desktop answers its page, closed. */
  app: (id: number, width: number, height: number, url: string) => tell("app", id, width, height, url),
  title: (id: number, title: string) => tell("title", id, title.replace(/\s+/g, " ")),
  say: (id: number, body: string) => tell("say", id, body),
  shut: (id: number) => tell("shut", id),
  /** One of the windows Orbital lists, of any program: given the keyboard, put out of sight, closed, or
   *  made as large as it goes (and back). */
  window: (id: number, deed: "focus" | "hide" | "close" | "max") => tell("win", id, deed),
  /** The desktop in front of the windows of the apps that are programs of their own, or back behind them. */
  front: (is: boolean) => tell("front", 0, is ? 1 : 0),
  /** Where the desktop is drawn over those windows though it is behind them: a menu of its strip. The
   *  page's width, then four numbers for each place (left, top, width, height), all in the page's own
   *  measure; nothing at all ends it. */
  over: (places: string) => tell("over", 0, places),
  /** A screenshot of the whole screen, or a recording of it started or ended. Counted by Orbital, done by
   *  helox-logs, which keeps it in the Pictures or Videos folder; `__heloxCaptured` is told where. */
  capture: (what: "shot" | "record") => tell("capture", 0, what),
  /** A person's words about one of those, by its number ("E012") and its file: they go into a text file
   *  beside that file, and to the log under that number. */
  note: (event: string, path: string, words: string) => tell("note", 0, event, path || "-", words.replace(/\s+/g, " ")),
  /** One of those taken by mistake: its file is removed, and the log says so under its number. */
  drop: (event: string, path: string) => tell("drop", 0, event, path || "-"),
};
