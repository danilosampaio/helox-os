import { useEffect, useState } from "react";

/** Where an icon's picture is: a plain name is of the first set (fluent.ts), `emoji/NAME` of the second
 *  (emoji.ts). */
export const iconFile = (icon: string) => `icons/${icon.includes("/") ? icon : `fluent/${icon}`}.svg`;

const KEPT = "helox-dock-icons";
const read = (): Record<string, string> => {
  try {
    return JSON.parse(localStorage.getItem(KEPT) ?? "{}") as Record<string, string>;
  } catch {
    return {};
  }
};
const watchers = new Set<() => void>();

/** The icon a person chose for an app of the dock, by the app's id: kept by the engine for this person. */
export function useChosenIcons() {
  const [chosen, setChosen] = useState(read);
  useEffect(() => {
    const changed = () => setChosen(read());
    watchers.add(changed);
    return () => void watchers.delete(changed);
  }, []);
  return chosen;
}

/** Another icon for that app, or with none its own again. */
export function chooseIcon(app: string, icon: string | null) {
  const chosen = read();
  if (icon) chosen[app] = icon;
  else delete chosen[app];
  try {
    localStorage.setItem(KEPT, JSON.stringify(chosen));
  } catch {
    // Not kept, then: it holds until the page is loaded again.
  }
  watchers.forEach((watcher) => watcher());
}
