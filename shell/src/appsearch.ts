import type { App } from "./apps";
import { plain } from "./iconsearch";

/** The apps with what was typed in their title and, after them, those with it in their program's own name: "firefox" finds the browser. */
export function searchApps<T extends Pick<App, "title" | "program">>(apps: readonly T[], typed: string): readonly T[] {
  const wanted = plain(typed.trim());
  const byTitle = apps.filter((app) => plain(app.title).includes(wanted));
  return [...byTitle, ...apps.filter((app) => app.program && plain(app.program).includes(wanted) && !byTitle.includes(app))];
}
