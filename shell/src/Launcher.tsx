import { cn } from "cn";
import { X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import type { App } from "./apps";
import { t } from "./messages";

type Props = { apps: readonly App[]; onClose: () => void; onLaunch: (app: App) => void; onDrop: (app: App) => void };

/** Without accents and in small letters, so that "editor" finds "Editor" and "configuracoes" finds "Configurações". */
const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** The list of every app, to pick one by typing part of its name: opened from the mark in the top strip or Alt+Space. */
export function Launcher({ apps, onClose, onLaunch, onDrop }: Props) {
  const [typed, setTyped] = useState("");
  const [at, setAt] = useState(0);
  const field = useRef<HTMLInputElement>(null);
  const found = useMemo(() => apps.filter((app) => plain(app.title).includes(plain(typed.trim()))), [apps, typed]);
  const chosen = found[Math.min(at, found.length - 1)];

  // An app's page may have had the keyboard: it is taken for the field, whatever opened the list.
  useEffect(() => field.current?.focus(), []);

  const launch = (app: App | undefined) => {
    if (!app) return;
    onClose();
    onLaunch(app);
  };

  return (
    <div className="absolute inset-0 z-40 grid place-items-start justify-center bg-background/50 pt-[14vh]" onPointerDown={(event) => event.target === event.currentTarget && onClose()}>
      <div role="dialog" aria-label={t.launcher} className="hud-corners relative w-[min(30rem,90vw)] border border-primary/50 bg-card shadow-[0_0_30px_-6px_var(--primary)]">
        <input
          ref={field}
          role="combobox"
          aria-expanded
          aria-controls="launcher-list"
          aria-activedescendant={chosen && `launcher-${chosen.id}`}
          aria-label={t.launcherSearch}
          placeholder={t.launcherSearch}
          spellCheck={false}
          className="h-11 w-full border-b border-primary/30 bg-transparent px-4 font-mono text-sm text-foreground outline-none select-text placeholder:text-muted-foreground"
          value={typed}
          onChange={(event) => {
            setTyped(event.target.value);
            setAt(0);
          }}
          onKeyDown={(event) => {
            if (event.key === "Escape") onClose();
            else if (event.key === "Enter") launch(chosen);
            else if (event.key === "ArrowDown") setAt((now) => Math.min(now + 1, found.length - 1));
            else if (event.key === "ArrowUp") setAt((now) => Math.max(now - 1, 0));
            else return;
            event.preventDefault();
          }}
          // The list stays only while it has the keyboard: a click on an app's page ends it.
          onBlur={onClose}
        />
        <ul id="launcher-list" role="listbox" aria-label={t.launcher} className="max-h-[50vh] overflow-auto p-1">
          {found.map((app) => (
            <li
              key={app.id}
              id={`launcher-${app.id}`}
              role="option"
              aria-selected={app === chosen}
              className={cn("flex cursor-pointer items-center gap-3 px-3 py-2 font-mono text-xs tracking-[0.16em] text-muted-foreground uppercase", app === chosen && "bg-primary/15 text-foreground")}
              // Before the field loses the keyboard, which would close the list under the click.
              onPointerDown={(event) => {
                event.preventDefault();
                launch(app);
              }}
              onPointerMove={() => setAt(found.indexOf(app))}
            >
              <app.Icon aria-hidden className="size-4 text-primary" />
              <span className="min-w-0 flex-1 truncate">{app.title}</span>
              {app.site && (
                // A site kept as an app can be let go of here. Not a button of the list's own: the list is
                // worked with the arrows and Enter, this with the pointer.
                <span
                  role="button"
                  aria-label={t.browser.drop(app.title)}
                  title={t.browser.drop(app.title)}
                  className="grid size-6 flex-none place-items-center text-muted-foreground hover:text-destructive"
                  onPointerDown={(event) => {
                    event.preventDefault();
                    event.stopPropagation();
                    onDrop(app);
                  }}
                >
                  <X aria-hidden className="size-3.5" />
                </span>
              )}
            </li>
          ))}
          {found.length === 0 && <li className="px-3 py-2 font-mono text-xs text-muted-foreground">{t.launcherNone}</li>}
        </ul>
      </div>
    </div>
  );
}
