import { useEffect, useState } from "react";

import { locale, timeZone } from "./messages";
import { useNow } from "./now";
import { bridge } from "./system";

type System = { os: string; arch: string; user: string | null };

/** What is behind the windows: the lit grid, the frame's corners, and a ring of instruments around the time. */
export function Backdrop() {
  const now = useNow();
  const [system, setSystem] = useState<System | null>(null);
  // Told by the system itself, when the desktop has a link to it.
  useEffect(() => void bridge.call<System>("sys.info").then(setSystem, () => undefined), []);

  const facts = system && [
    ["os", system.os],
    ["arch", system.arch],
    ["user", system.user ?? "—"],
    ["screen", `${screen.width}×${screen.height}`],
  ];

  return (
    <div aria-hidden className="hud-wall pointer-events-none absolute inset-0 overflow-hidden">
      <div className="absolute top-1/2 left-1/2 grid size-[min(26rem,72vmin)] -translate-1/2 place-items-center text-primary">
        <svg viewBox="0 0 400 400" fill="none" stroke="currentColor" className="absolute inset-0 size-full">
          <g className="hud-turn">
            <circle cx="200" cy="200" r="192" strokeWidth="1" strokeDasharray="2 12" opacity="0.7" />
            <circle cx="200" cy="200" r="178" strokeWidth="7" strokeDasharray="150 34 46 34 12 34" opacity="0.85" />
          </g>
          <circle cx="200" cy="200" r="160" strokeWidth="1" opacity="0.35" />
          <g className="hud-turn-back">
            <circle cx="200" cy="200" r="142" strokeWidth="16" strokeDasharray="230 70 90 56" opacity="0.14" />
            <circle cx="200" cy="200" r="142" strokeWidth="2" strokeDasharray="70 22 8 22" opacity="0.9" />
          </g>
          <circle cx="200" cy="200" r="120" strokeWidth="9" strokeDasharray="1.5 7.9" opacity="0.55" />
          <circle cx="200" cy="200" r="104" strokeWidth="1" opacity="0.6" />
        </svg>
        <div className="relative text-center font-mono">
          <time dateTime={now.toISOString()} className="hud-glow block text-5xl font-semibold tracking-wider text-foreground tabular-nums">
            {now.toLocaleTimeString(locale, { timeZone, hour: "2-digit", minute: "2-digit", hour12: false })}
          </time>
          <span className="mt-1 block text-xs tracking-[0.3em] uppercase">{now.toLocaleDateString(locale, { timeZone, weekday: "short", day: "2-digit", month: "short" })}</span>
        </div>
      </div>

      {facts && (
        <dl className="hud-corners absolute top-5 right-5 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 border border-primary/25 bg-background/60 px-4 py-3 font-mono text-[11px] tracking-[0.2em] uppercase">
          {facts.map(([name, value]) => (
            <div key={name} className="contents">
              <dt className="text-muted-foreground">{name}</dt>
              <dd className="text-foreground">{value}</dd>
            </div>
          ))}
        </dl>
      )}
    </div>
  );
}
