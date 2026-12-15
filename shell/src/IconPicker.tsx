import { useEffect, useMemo, useState } from "react";

import { EMOJI } from "./emoji";
import { FLUENT } from "./fluent";
import { FLUENT_LINUX } from "./fluentlinux";
import { chooseIcon, iconFile } from "./icons";
import { searchIcons } from "./iconsearch";
import { t } from "./messages";
import { useVeil } from "./veil";

/** Every icon there is to choose from: the apps of the dock's own set first (`fluent-linux/NAME`), then the
 *  colour icons by their plain names, then the emoji (`emoji/NAME`). */
const ALL = [...FLUENT_LINUX.map((name) => `fluent-linux/${name}`), ...FLUENT, ...EMOJI.map((name) => `emoji/${name}`)];
const bare = (icon: string) => icon.replace(/^[a-z-]+\//, "");
/** How many are shown at once: the engine on Redox draws without a graphics card, and nobody reads two
 *  thousand icons; the words typed bring the others. */
const SHOWN = 320;

/**
 * More words to find each icon by than its name: Portuguese and English ones (static/icons/words.js, a file
 * of its own so that the desktop does not carry it until someone opens this panel). It is a script and not
 * fetched data because a page read from a file may not fetch another file.
 */
type Words = Record<string, string>;
const given = () => (window as unknown as { __heloxIconWords?: Words }).__heloxIconWords ?? null;
function useWords(): Words | null {
  const [words, setWords] = useState(given);
  useEffect(() => {
    if (words) return;
    const script = document.createElement("script");
    script.src = "icons/words.js";
    script.onload = () => setWords(given());
    document.head.append(script);
  }, []);
  return words;
}

/**
 * The icons of the two sets, to choose one for an app of the dock (a press of the right button on its icon
 * opens this): a panel over the dock, drawn over whatever window is in use. What is typed narrows them
 * down: every word typed has to begin a word of the icon's name (which is in English) or one of the words
 * kept for it, in Portuguese or English ("te" finds the telephone and not the battery; "jogo", "game" and
 * "terminal" all find something). Those found by their name come first. A press on an icon takes it, "the usual one"
 * gives the app back the icon it came with, and Escape or a press anywhere else closes the panel.
 */
export function IconPicker({ app, title, now, onClose }: { app: string; title: string; now: string; onClose: () => void }) {
  useVeil(true, onClose);
  const [asked, setAsked] = useState("");
  const words = useWords();
  const found = useMemo(() => searchIcons(ALL, asked, words), [asked, words]);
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
              title={bare(icon)}
              aria-label={bare(icon)}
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
