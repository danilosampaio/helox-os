/** What the desktop does at a key combination, wherever the keyboard is: on the desktop or inside an app. */
/** "monitor" has no keys of its own: it is how the meters of the top strip open the System monitor. */
export type Shortcut = "switch" | "close" | "launcher" | "lock" | "terminal" | "files" | "shot" | "monitor";

/** The shortcut a key press is, if it is one. Alt+Tab, Alt+F4, Alt+Space, Ctrl+Alt+T, Ctrl+Alt+L, Print
 *  Screen or Ctrl+Alt+S (not every keyboard's Print Screen reaches Redox), and with the system key: L and E. */
export function shortcutOf(event: KeyboardEvent): Shortcut | null {
  const key = event.key.toLowerCase();
  if (key === "printscreen") return "shot";
  if (event.altKey && !event.ctrlKey && !event.metaKey) {
    if (key === "tab") return "switch";
    if (key === "f4") return "close";
    if (event.code === "Space") return "launcher";
  }
  if (event.ctrlKey && event.altKey && key === "t") return "terminal";
  if (event.ctrlKey && event.altKey && key === "s") return "shot";
  if ((event.ctrlKey && event.altKey && key === "l") || (event.metaKey && key === "l")) return "lock";
  if (event.metaKey && key === "e") return "files";
  return null;
}
