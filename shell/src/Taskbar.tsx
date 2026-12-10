import { Minimize2, Minus, X } from "lucide-react";
import type { Dispatch } from "react";

import { locale, t, timeZone } from "./messages";
import { CaptureButtons } from "./CaptureButtons";
import { PowerMenu } from "./PowerMenu";
import { SystemTray } from "./SystemTray";
import { Volume } from "./Volume";
import type { Reading } from "./meters";
import type { Network } from "./network";
import { useNow } from "./now";
import type { OutsideWindow } from "./outside";
import { titleOf, type Action, type WindowState } from "./windows";

type Props = {
  windows: readonly WindowState[];
  active: WindowState | undefined;
  dispatch: Dispatch<Action>;
  /** The windows that are not the page's own, and what a press on the tab of one asks. */
  outside: readonly OutsideWindow[];
  onOutside: (win: OutsideWindow) => void;
  /** What the buttons beside the name of a window as large as it goes ask of it. */
  onWindow: (id: number, deed: "hide" | "max" | "close") => void;
  /** The window of another program that is in use, or was when the strip was pressed. */
  shown: OutsideWindow | undefined;
  onLauncher: () => void;
  onLock: () => void;
  onMonitor: () => void;
  /** The machine's figures and its place on the network, for the meters. */
  reading: Reading | null;
  network: Network | null;
  /** A screenshot, or a recording of the screen started or ended. */
  onCapture: (what: "shot" | "record") => void;
};

/** The tab of a window that was put away: the way to bring it back. */
const TAB = "h-5 max-w-40 truncate border border-dashed border-primary/30 px-2 text-[10px] tracking-[0.18em] text-muted-foreground uppercase outline-none hover:border-primary/70 hover:text-foreground focus-visible:border-primary focus-visible:text-foreground";

const BUTTON = "grid size-5 flex-none place-items-center border border-transparent text-primary outline-none hover:border-primary/60 hover:bg-primary/15 focus-visible:border-primary focus-visible:bg-primary/15";

/**
 * The strip at the top: the desktop's mark, the name of the window in use, the date and time, and the way
 * out. No tab for each window (Alt+Tab goes round them): only a window that was put away has one, to bring
 * it back by. It is a line over the wall, not a bar of its own.
 */
export function Taskbar({ windows, active, dispatch, outside, onOutside, onWindow, shown, onLauncher, onLock, onMonitor, onCapture, reading, network }: Props) {
  const now = useNow();
  const outsideInUse = active ? undefined : shown;
  const inUse = active ? titleOf(active) : outsideInUse?.title;
  // Orbital lists them by who had the keyboard last; the tabs keep the order the windows were opened in.
  const putAway = outside.filter((win) => win.hidden).sort((a, b) => a.id - b.id);
  return (
    <header id="taskbar" className="relative z-10 flex h-7 flex-none items-center gap-3 border-b border-primary/15 px-3 font-mono text-xs tracking-[0.18em] uppercase">
      <button
        type="button"
        aria-label={t.launcher}
        title={`${t.launcher} (Alt+Space)`}
        onClick={onLauncher}
        className="hud-glow -mx-1.5 flex h-6 flex-none items-center gap-2 px-1.5 font-semibold tracking-[0.18em] text-primary uppercase outline-none hover:bg-primary/15 focus-visible:bg-primary/15"
      >
        <svg aria-hidden viewBox="0 0 16 16" className="size-4" fill="none" stroke="currentColor" strokeWidth="1.5">
          <path d="M8 1.2 14 4.6v6.8L8 14.8 2 11.4V4.6Z" />
          <circle cx="8" cy="8" r="2" fill="currentColor" stroke="none" />
        </svg>
        Helox
      </button>
      <div role="toolbar" className="running flex min-w-0 flex-1 items-center gap-1.5 overflow-hidden">
        {/* A window as large as it goes has no title bar of its own (Orbital leaves it out): its buttons are here,
            before its name: after it they moved with the name's length. Not for a window that has buttons of
            its own in its own bar: there they would be there twice. */}
        {outsideInUse?.maximized && !outsideInUse.ownButtons && (
          <span className="mr-1.5 flex flex-none items-center gap-1">
            <button type="button" aria-label={t.minimize} title={t.minimize} className={BUTTON} onClick={() => onWindow(outsideInUse.id, "hide")}>
              <Minus aria-hidden className="size-3" />
            </button>
            <button type="button" aria-label={t.restore} title={t.restore} className={BUTTON} onClick={() => onWindow(outsideInUse.id, "max")}>
              <Minimize2 aria-hidden className="size-3" />
            </button>
            <button type="button" aria-label={t.close} title={`${t.close} (Alt+F4)`} className={`${BUTTON} hover:border-destructive hover:text-destructive`} onClick={() => onWindow(outsideInUse.id, "close")}>
              <X aria-hidden className="size-3" />
            </button>
          </span>
        )}
        {inUse && <span className="in-use mr-1.5 max-w-[40%] truncate text-[11px] text-foreground/85">{inUse}</span>}
        {windows.filter((win) => win.minimized).map((win) => (
          <button key={win.id} type="button" className={TAB} onClick={() => dispatch({ type: "focus", id: win.id })}>
            {titleOf(win)}
          </button>
        ))}
        {putAway.map((win) => (
          <button key={`o${win.id}`} type="button" className={TAB} onClick={() => onOutside(win)}>
            {win.title}
          </button>
        ))}
      </div>
      <SystemTray reading={reading} network={network} onMonitor={onMonitor} />
      <time dateTime={now.toISOString()} className="clock flex-none text-foreground tabular-nums">
        {now.toLocaleDateString(locale, { timeZone, day: "2-digit", month: "2-digit" })}
        <span className="mx-2 text-primary/60">//</span>
        {now.toLocaleTimeString(locale, { timeZone, hour: "2-digit", minute: "2-digit", hour12: false })}
      </time>
      <Volume />
      <CaptureButtons onCapture={onCapture} />
      <PowerMenu prefix="session" onLock={onLock} />
    </header>
  );
}
