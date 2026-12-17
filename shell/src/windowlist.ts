/** `maximized`: as large as it goes, and then without a title bar of Orbital's (the strip has its buttons).
 *  `ownButtons`: it is, and draws a bar of its own with its own buttons (the COSMIC apps): the strip shows none.
 *  `seeThrough`: it is, and lets what is behind it show (the terminal): the desktop under it is still in sight. */
export type OutsideWindow = { id: number; title: string; focused: boolean; hidden: boolean; maximized: boolean; ownButtons: boolean; seeThrough: boolean };

/**
 * Orbital's list of windows (`/scheme/orbital/windows`, our change to it), as the window program passes it
 * on: a line for each window, its number, whether it has the keyboard, how it stands (1 hidden; 2 as large
 * as it goes, 3 the same with its own bar; 4 and 5 are 2 and 3 for a window one can see through) and its
 * title, with tabs between. The window program's own helpers have windows too, with no name: they are not
 * a person's windows and are left out.
 */
export function parseWindowList(lines: string): OutsideWindow[] {
  return lines
    .split("\n")
    .filter(Boolean)
    .map((line) => {
      const [id, focused, stands, ...title] = line.split("\t");
      return {
        id: Number(id),
        focused: focused === "1",
        hidden: stands === "1",
        maximized: stands === "2" || stands === "3" || stands === "4" || stands === "5",
        ownButtons: stands === "3" || stands === "5",
        seeThrough: stands === "4" || stands === "5",
        title: title.join(" "),
      };
    })
    .filter((win) => win.title !== "");
}

/** Whether nobody sees the desktop: a window as large as the screen, in sight, that lets nothing show
 *  through, and nothing of the desktop's shown over the windows (`veiled`: the dock called up, a panel). */
export function isCovered(windows: readonly OutsideWindow[], veiled: boolean): boolean {
  return !veiled && windows.some((win) => win.maximized && !win.seeThrough && !win.hidden);
}

/** Whether a window is that of a site installed as an app in Firefox, which names it "PAGE — NAME in Nightly". */
export function isWebAppWindow(title: string, name: string): boolean {
  return ["Nightly", "Firefox", "Mozilla Firefox"].some((browser) => title === `${name} in ${browser}` || title.endsWith(`— ${name} in ${browser}`));
}
