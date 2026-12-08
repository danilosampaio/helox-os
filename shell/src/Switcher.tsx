import { AppWindow } from "lucide-react";

import { useVeil } from "./veil";

export type Switched = { key: string; title: string; go: () => void };

/** How far the cards stand from the middle of their ring, and the most two neighbours are apart on it. */
const RADIUS = 440;
const APART = 46;

/**
 * Alt+Tab: the open windows as cards on a ring seen from inside, the one that letting go of Alt will
 * bring up in front and the others going round to either side. Each Tab turns the ring by one card. It
 * is a band across the middle of the screen, drawn over whatever window is in use (`data-over-windows`,
 * see App.tsx); the cards carry the windows' names, not pictures of them: Orbital has none to give.
 */
export function Switcher({ items, index }: { items: readonly Switched[]; index: number }) {
  useVeil(true, () => undefined);
  const count = items.length;
  const step = Math.min(360 / count, APART);
  return (
    <div data-over-windows role="listbox" aria-activedescendant={`switch-${items[index]?.key}`} className="absolute inset-x-0 top-1/2 z-40 h-64 -translate-y-1/2 overflow-hidden border-y border-primary/40 bg-background shadow-[0_0_20px_-10px_var(--primary)] [perspective:1100px]">
      {items.map((item, i) => {
        // The short way round the ring from the card in front.
        let away = i - index;
        if (away > count / 2) away -= count;
        if (away < -count / 2) away += count;
        const angle = away * step;
        const front = away === 0;
        return (
          <div
            key={item.key}
            id={`switch-${item.key}`}
            role="option"
            aria-selected={front}
            className={`absolute top-1/2 left-1/2 -mt-[4.5rem] -ml-32 grid h-36 w-64 content-center justify-items-center gap-3 border px-4 font-mono transition-[transform,opacity] duration-300 ease-out ${
              front ? "border-primary bg-primary/15 text-foreground shadow-[0_0_16px_-6px_var(--primary)]" : "border-primary/30 bg-card text-muted-foreground"
            }`}
            style={{ transform: `translateZ(${-RADIUS}px) rotateY(${angle}deg) translateZ(${RADIUS}px)`, opacity: Math.abs(angle) > 100 ? 0 : 1 }}
          >
            <AppWindow aria-hidden className={`size-9 ${front ? "text-primary drop-shadow-[0_0_4px_var(--primary)]" : ""}`} />
            <span className="w-full truncate text-center text-xs tracking-[0.14em] uppercase">{item.title}</span>
          </div>
        );
      })}
    </div>
  );
}
