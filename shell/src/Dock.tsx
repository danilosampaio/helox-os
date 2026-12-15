import { useEffect, useRef, useState } from "react";

import type { App } from "./apps";
import { draw, HORIZON, RIPPLE_LIFE, type Ripple } from "./fabric";
import { IconPicker } from "./IconPicker";
import { iconFile, useChosenIcons } from "./icons";
import { t } from "./messages";
import { useVeil } from "./veil";

/** `apps`: the desktop's own, then, from `installedFrom` on, those that packages installed, behind a divider. */
/** `covered`: a window lies over the whole desktop and lets nothing show through: nobody sees the dock. */
type Props = { apps: readonly App[]; installedFrom: number; running: ReadonlySet<App["id"]>; onLaunch: (app: App) => void; covered?: boolean };

/** The dock's icons are in colour inside the ring, which alone stays in the desktop's light: the Fluent
 *  icon theme for Linux (GPL-3.0), in static/icons/fluent-linux/, each app naming its own (or the one a
 *  person chose for it: the right button on an icon opens the sets to choose from). With `icons=neon` in
 *  the page's address (the session gives it when the file /etc/webdesk/dock-icons says "neon"), or for an
 *  app that has no file there, the line icon in the desktop's light, as the dock had before. */
const asked = new URLSearchParams(location.hash.slice(1)).get("icons") ?? new URLSearchParams(location.search).get("icons");
const SET = asked === "neon" ? null : "fluent";
/** With `floor=wave` (the file /etc/webdesk/dock-floor saying "wave"), the cloth undulates instead of
 *  running toward the eye: a test, beside the usual way (see fabric.ts). */
const WAVE = (new URLSearchParams(location.hash.slice(1)).get("floor") ?? new URLSearchParams(location.search).get("floor")) === "wave";

/** How far the pointer's pull on an icon reaches, in pixels. */
const PULL = 60;

/**
 * The dock: the apps as discs of light that hover, still, over a digital fabric that moves under them, and
 * come forward under the pointer or the keyboard while the cloth sinks beneath them.
 */
export function Dock({ apps, installedFrom, running, onLaunch, covered = false }: Props) {
  const footer = useRef<HTMLElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const icons = useRef<(HTMLButtonElement | null)[]>([]);
  // How many of an app's pictures could not be had: its own icon first (if it has one), then the set's.
  const [missing, setMissing] = useState<Record<string, number>>({});
  const chosen = useChosenIcons();
  const [choosing, setChoosing] = useState<App | null>(null);
  const pictures = (app: App) => (SET ? [...(app.own && !chosen[app.id] ? [`file://${app.own}`] : []), iconFile(chosen[app.id] ?? app.icon)] : []);
  const picture = (app: App) => pictures(app)[chosen[app.id] ? 0 : (missing[app.id] ?? 0)];
  /** Where the pointer is across the dock, while it is over it. */
  const pointer = useRef<number | null>(null);
  const ripples = useRef<Ripple[]>([]);
  const clock = useRef(0);
  // A window made as large as it goes lies over the dock. The pointer taken down to the bottom edge of
  // the screen calls the dock up over it (Orbital gives the desktop the pointer on the last rows of the
  // screen, and draws over the windows what the desktop marks, see App.tsx); it goes back under when the
  // pointer has left it for a moment, or when something was started from it.
  const [called, setCalled] = useState(false);
  const leaving = useRef(0);
  useVeil(called, () => setCalled(false));
  useEffect(() => {
    const onMove = (event: PointerEvent) => {
      if (event.clientY < innerHeight - 4) return;
      clearTimeout(leaving.current);
      setCalled(true);
    };
    addEventListener("pointermove", onMove);
    return () => removeEventListener("pointermove", onMove);
  }, []);

  const began = useRef(performance.now());
  useEffect(() => {
    const ctx = canvas.current?.getContext("2d");
    // Under a window that covers the desktop the cloth is not drawn at all (see App.tsx): no frame is
    // even asked for, and the drawing starts again where it was when the desktop is back in sight.
    if (covered || !footer.current || !canvas.current || !ctx) return;
    const still = matchMedia("(prefers-reduced-motion: reduce)");
    const weights: number[] = [];
    const start = began.current;
    let frame = 0;
    let painted = 0;
    let busy = false;

    const paint = (now: number) => {
      frame = requestAnimationFrame(paint);
      // The engine on Redox paints without a graphics card, and every frame costs it: the cloth is drawn
      // thirty times a second while something on it is changing, and twelve when it only breathes,
      // a pointer at rest on the dock included.
      if (now - painted < (busy ? 33 : 80) || document.hidden || !footer.current || !canvas.current) return;
      painted = now;
      const width = footer.current.clientWidth;
      const height = footer.current.clientHeight;
      const scale = Math.min(devicePixelRatio || 1, 2);
      if (canvas.current.width !== Math.round(width * scale) || canvas.current.height !== Math.round(height * scale)) {
        canvas.current.width = Math.round(width * scale);
        canvas.current.height = Math.round(height * scale);
      }
      const t = still.matches ? 0 : (now - start) / 1000;
      clock.current = t;
      ripples.current = ripples.current.filter((r) => t - r.born < RIPPLE_LIFE);

      let settling = false;
      const floaters = icons.current.map((icon, i) => {
        if (!icon) return { x: 0, weight: 0 };
        const x = icon.offsetLeft + icon.offsetWidth / 2;
        const near = pointer.current === null ? 0 : Math.exp(-(((pointer.current - x) / PULL) ** 2));
        const wanted = Math.max(near, icon === document.activeElement && icon.matches(":focus-visible") ? 1 : 0);
        // Nearly there in a tenth of a second: slower, it felt late under the pointer.
        const weight = (weights[i] ?? 0) + (wanted - (weights[i] ?? 0)) * 0.45;
        if (Math.abs(wanted - weight) > 0.01) settling = true;
        weights[i] = weight;
        // It stands still over the moving cloth, and comes up and forward as it is reached for.
        const rise = 8 * weight;
        // What moves is the disc inside: the button itself stays put, so that what is under the pointer never changes by itself.
        (icon.firstElementChild as HTMLElement).style.transform = `translateY(${(-rise).toFixed(2)}px) scale(${(1 + 0.24 * weight).toFixed(3)})`;
        return { x, weight };
      });

      busy = settling || ripples.current.length > 0;
      ctx.setTransform(scale, 0, 0, scale, 0, 0);
      draw(ctx, width, height, t, floaters, ripples.current, WAVE);
    };
    frame = requestAnimationFrame(paint);
    return () => cancelAnimationFrame(frame);
  }, [covered]);

  return (
    <footer
      ref={footer}
      id="dock"
      className="relative h-27 flex-none animate-in duration-700 fade-in"
      data-over-windows={called || undefined}
      // The panel of icons is a part of the dock for React, so the pointer's moves over it come here too:
      // while it is open, the pointer is nowhere on the dock.
      onPointerMove={(event) => (pointer.current = choosing ? null : event.clientX - event.currentTarget.getBoundingClientRect().left)}
      onPointerEnter={() => clearTimeout(leaving.current)}
      onPointerLeave={() => {
        pointer.current = null;
        clearTimeout(leaving.current);
        leaving.current = window.setTimeout(() => setCalled(false), 400);
      }}
    >
      <canvas ref={canvas} aria-hidden className="absolute inset-0 size-full" />
      <nav aria-label={t.launcher} className="absolute inset-x-0 flex justify-center gap-5" style={{ top: HORIZON + 22 }}>
        {apps.map((app, i) => (
          <button
            key={app.id}
            onContextMenu={(asked) => {
              asked.preventDefault();
              if (!SET) return;
              pointer.current = null;
              setChoosing(app);
            }}
            style={i === installedFrom && i > 0 ? { marginLeft: "1.6rem" } : undefined}
            ref={(element) => void (icons.current[i] = element)}
            type="button"
            aria-label={app.title}
            data-app={app.id}
            data-running={running.has(app.id) || undefined}
            onClick={(event) => {
              const icon = event.currentTarget;
              ripples.current.push({ x: icon.offsetLeft + icon.offsetWidth / 2, born: clock.current });
              onLaunch(app);
              setCalled(false);
            }}
            className="group relative size-12 origin-bottom rounded-full outline-none"
          >
            {/* Before the first app that a package installed: a line between the desktop's own and those. */}
            {i === installedFrom && i > 0 && <span aria-hidden className="pointer-events-none absolute top-1 bottom-1 -left-[1.45rem] w-px bg-primary/60 shadow-[0_0_4px_var(--primary)]" />}
            <span className="pointer-events-none absolute inset-0 grid origin-bottom place-items-center text-primary">
            <svg aria-hidden viewBox="0 0 60 60" className="absolute inset-0 size-full overflow-visible">
              <circle cx="30" cy="30" r="29" fill="#02121b" stroke="currentColor" strokeWidth="1.5" className="opacity-90" />
              <circle cx="30" cy="30" r="24.5" fill="none" stroke="currentColor" strokeWidth="3" strokeDasharray="34 8 6 8" className="hud-turn opacity-70 group-hover:opacity-100 group-focus-visible:opacity-100" />
              {/* The inner disc is the ground of a line icon; an icon in colour stands in the ring by itself, larger. */}
              {!picture(app) && <circle cx="30" cy="30" r="19.5" fill="url(#dock-disc)" stroke="currentColor" strokeWidth="0.75" className="opacity-95" />}
            </svg>
            {picture(app) ? (
              <img aria-hidden alt="" src={picture(app)} draggable={false} className="relative size-[33px]" onError={() => setMissing((before) => ({ ...before, [app.id]: (before[app.id] ?? 0) + 1 }))} />
            ) : (
              <app.Icon aria-hidden className="relative size-5 drop-shadow-[0_0_3px_var(--primary)]" />
            )}
            <span className="pointer-events-none absolute -top-6 border border-primary/60 bg-background/90 px-2 py-0.5 font-mono text-[11px] tracking-[0.18em] whitespace-nowrap text-foreground uppercase opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100">
              {app.title}
            </span>
            {running.has(app.id) && <span aria-hidden className="absolute -bottom-2.5 h-0.5 w-5 bg-primary shadow-[0_0_4px_var(--primary)]" />}
            </span>
          </button>
        ))}
      </nav>
      {choosing && <IconPicker app={choosing.id} title={choosing.title} now={chosen[choosing.id] ?? choosing.icon} onClose={() => setChoosing(null)} />}
      {/* The inside of every disc: lit from above, so that it reads as a rounded thing and not a flat one. */}
      <svg aria-hidden className="absolute size-0">
        <defs>
          <radialGradient id="dock-disc" cx="50%" cy="28%" r="75%">
            <stop offset="0%" stopColor="#1b6f86" />
            <stop offset="55%" stopColor="#06222e" />
            <stop offset="100%" stopColor="#010a10" />
          </radialGradient>
        </defs>
      </svg>
    </footer>
  );
}
