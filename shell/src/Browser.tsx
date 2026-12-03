import { ArrowLeft, ArrowRight, PackagePlus, RotateCw, X } from "lucide-react";
import { useEffect, useRef, useState, type FormEvent } from "react";

import { Button } from "./components/ui/button";
import { errorText, t } from "./messages";
import { sites, sitesByWindow, type SiteState } from "./sites";
import { notify } from "./notices";
import { keepWebApp } from "./webapps";
import type { Rect } from "./windows";

const HOME = "https://duckduckgo.com/";

/** What was typed in the address field as an address: itself when it looks like one, a search for it otherwise. */
export function addressOf(typed: string): string {
  const text = typed.trim();
  if (/^[a-z][a-z0-9+.-]*:/i.test(text)) return text;
  // A machine named by its number, or this one, is rarely served over https; everything else is tried so first.
  const plain = /^(localhost|\d{1,3}(\.\d{1,3}){3})(:\d+)?(\/|$)/.test(text);
  if (!/\s/.test(text) && (text.includes(".") || plain)) return `${plain ? "http" : "https"}://${text}`;
  return `https://duckduckgo.com/?q=${encodeURIComponent(text)}`;
}

type Props = {
  /** The window's number, which is also the site's. */
  id: number;
  /** The address to open at, for a site kept as an app: the window is then that site's, with no way to keep it again. */
  home?: string;
  /** Where the window is: the site follows it. */
  rect: Rect;
  maximized: boolean;
  /** Whether the site may be on screen: its window in front, not being moved, and nothing of the desktop over it. */
  shown: boolean;
  onTitle: (title: string) => void;
};

/**
 * The inside of the web browser's window: the address field and the buttons, and under them the place where
 * the window program shows the site. In an ordinary browser, where no such program is, a frame stands in:
 * enough to work on this, though most sites refuse to be framed.
 */
export function Browser({ id, home, rect, maximized, shown, onTitle }: Props) {
  const start = home ?? HOME;
  const native = sitesByWindow();
  const hole = useRef<HTMLDivElement>(null);
  const [site, setSite] = useState<SiteState>({ id, title: "", url: start, loading: true, back: false, forward: false });
  const [typed, setTyped] = useState(start);
  const [editing, setEditing] = useState(false);
  const titled = useRef(onTitle);
  titled.current = onTitle;

  // Where the site goes: the place kept for it in the window, as far as that is inside the desktop. The page
  // cuts off what of a window hangs over the top strip or the dock; the window program would not.
  const box = () => {
    const at = hole.current!.getBoundingClientRect();
    const within = document.getElementById("desktop")!.getBoundingClientRect();
    const left = Math.max(at.left, within.left);
    const top = Math.max(at.top, within.top);
    return { x: left, y: top, width: Math.max(Math.min(at.right, within.right) - left, 1), height: Math.max(Math.min(at.bottom, within.bottom) - top, 1) };
  };

  useEffect(() => {
    if (!native) return;
    sites.open(id, box(), start, (state) => {
      setSite(state);
      titled.current(state.title);
    });
    return () => sites.close(id);
  }, [id, native, start]);

  // The site follows its window, and the size the desktop itself has.
  useEffect(() => {
    if (!native) return;
    sites.place(id, box());
    const watcher = new ResizeObserver(() => sites.place(id, box()));
    watcher.observe(hole.current!);
    return () => watcher.disconnect();
  }, [id, native, rect.x, rect.y, rect.width, rect.height, maximized]);

  useEffect(() => {
    if (native) sites.show(id, shown);
  }, [id, native, shown]);

  // The field shows where the site is, except while something is being typed in it.
  useEffect(() => {
    if (!editing) setTyped(site.url);
  }, [site.url, editing]);

  const go = (event: FormEvent) => {
    event.preventDefault();
    if (!typed.trim()) return;
    const url = addressOf(typed);
    setEditing(false);
    setSite((now) => ({ ...now, url, loading: true }));
    if (native) sites.go(id, url);
    (document.activeElement as HTMLElement | null)?.blur();
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col bg-background text-sm text-foreground">
      <form className="flex flex-none items-center gap-1 border-b p-1.5" onSubmit={go}>
        <Button type="button" variant="ghost" size="icon-sm" aria-label={t.browser.back} title={t.browser.back} disabled={!site.back} onClick={() => sites.back(id)}>
          <ArrowLeft />
        </Button>
        <Button type="button" variant="ghost" size="icon-sm" aria-label={t.browser.forward} title={t.browser.forward} disabled={!site.forward} onClick={() => sites.forward(id)}>
          <ArrowRight />
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label={site.loading ? t.browser.stop : t.browser.reload}
          title={site.loading ? t.browser.stop : t.browser.reload}
          disabled={!native}
          onClick={() => (site.loading ? sites.stop(id) : sites.reload(id))}
        >
          {site.loading ? <X /> : <RotateCw />}
        </Button>
        <input
          spellCheck={false}
          autoCapitalize="none"
          aria-label={t.browser.address}
          placeholder={t.browser.address}
          className="h-7 min-w-0 flex-1 rounded-md border bg-background px-2 font-mono text-xs outline-none select-text focus-visible:border-ring"
          value={typed}
          onFocus={(event) => {
            setEditing(true);
            // After the click that brought the keyboard here has finished, or it would undo the selection:
            // what is typed next takes the place of the whole address.
            const field = event.target;
            setTimeout(() => field.select());
          }}
          onBlur={() => setEditing(false)}
          onChange={(event) => setTyped(event.target.value)}
        />
        {!home && (
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={t.browser.keep}
            title={t.browser.keep}
            disabled={!/^https?:/.test(site.url)}
            onClick={() => {
              // The site's own name for itself, which usually comes before a dash or a bar in its title.
              const name = site.title.split(/\s[-–—|·:]\s/)[0]!.trim().slice(0, 28) || new URL(site.url).hostname;
              keepWebApp(name, site.url).then(
                () => notify(t.browser.kept(name)),
                (failure) => notify(errorText(failure)),
              );
            }}
          >
            <PackagePlus />
          </Button>
        )}
      </form>
      <div ref={hole} className="relative min-h-0 flex-1 bg-background">
        {native ? (
          // What is seen while the site is out of sight: its name, where the site itself would be.
          <p className="absolute inset-0 grid place-items-center px-6 text-center font-mono text-xs tracking-[0.14em] text-muted-foreground uppercase">{site.title || site.url}</p>
        ) : (
          <iframe title={t.apps.browser} src={site.url} sandbox="allow-scripts allow-forms allow-same-origin" className="size-full border-0 bg-white" />
        )}
      </div>
    </div>
  );
}
