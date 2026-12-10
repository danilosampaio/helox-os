import { useMemo, useState } from "react";

import { EMOJI } from "./emoji";
import { FLUENT } from "./fluent";
import { chooseIcon, iconFile } from "./icons";
import { t } from "./messages";
import { useVeil } from "./veil";

/** Every icon there is to choose from: the first set by its plain names, the second as `emoji/NAME`. */
const ALL = [...FLUENT, ...EMOJI.map((name) => `emoji/${name}`)];
/** How many are shown at once: the engine on Redox draws without a graphics card, and nobody reads two
 *  thousand icons; the words typed bring the others. */
const SHOWN = 320;

/**
 * The icons of the two sets, to choose one for an app of the dock (a press of the right button on its icon
 * opens this): a panel over the dock, drawn over whatever window is in use. What is typed narrows them
 * down, by the words of their names (which are in English); a press on an icon takes it, "the usual one"
 * gives the app back the icon it came with, and Escape or a press anywhere else closes the panel.
 */
export function IconPicker({ app, title, now, onClose }: { app: string; title: string; now: string; onClose: () => void }) {
  useVeil(true, onClose);
  const [asked, setAsked] = useState("");
  const found = useMemo(() => {
    const words = asked.toLowerCase().split(/[\s-]+/).filter(Boolean);
    return words.length ? ALL.filter((icon) => words.every((word) => icon.includes(word))) : ALL;
  }, [asked]);
  return (
    <div data-over-windows className="fixed inset-0 z-50" onPointerDown={(pressed) => pressed.target === pressed.currentTarget && onClose()} onContextMenu={(wanted) => wanted.preventDefault()}>
      <div role="dialog" aria-label={t.dockIcon.title(title)} className="hud-corners absolute bottom-32 left-1/2 grid w-[44rem] -translate-x-1/2 gap-2 border border-primary/50 bg-card p-3 shadow-[0_0_14px_-8px_var(--primary)]">
        <div className="flex items-center justify-between gap-3 font-mono text-xs tracking-[0.14em] text-primary uppercase">
          <span className="flex-none">{t.dockIcon.title(title)}</span>
          <input
            type="search"
            autoFocus
            aria-label={t.dockIcon.search}
            placeholder={t.dockIcon.search}
            className="h-7 min-w-0 flex-1 border border-primary/30 bg-background px-2 font-sans text-sm tracking-normal text-foreground normal-case outline-none placeholder:text-muted-foreground focus-visible:border-primary"
            value={asked}
            onChange={(typed) => setAsked(typed.target.value)}
            onKeyDown={(key) => key.key === "Escape" && onClose()}
          />
          <button type="button" className="flex-none border border-primary/30 px-3 py-1 text-muted-foreground outline-none hover:border-primary hover:text-foreground" onClick={() => (chooseIcon(app, null), onClose())}>
            {t.dockIcon.usual}
          </button>
        </div>
        <div className="grid max-h-72 grid-cols-[repeat(16,minmax(0,1fr))] gap-1 overflow-y-auto pr-1">
          {found.slice(0, SHOWN).map((icon) => (
            <button
              key={icon}
              type="button"
              title={icon.replace("emoji/", "")}
              aria-label={icon.replace("emoji/", "")}
              aria-pressed={icon === now}
              className={`grid aspect-square place-items-center border outline-none hover:border-primary hover:bg-primary/15 ${icon === now ? "border-primary bg-primary/15" : "border-transparent"}`}
              onClick={() => (chooseIcon(app, icon), onClose())}
            >
              <img alt="" src={iconFile(icon)} draggable={false} loading="lazy" className="size-7" />
            </button>
          ))}
        </div>
        <p role="status" className="text-xs text-muted-foreground">
          {found.length > SHOWN ? t.dockIcon.some(SHOWN, found.length) : t.dockIcon.count(found.length)}
        </p>
      </div>
    </div>
  );
}
