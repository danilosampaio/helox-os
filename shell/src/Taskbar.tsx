import type { Dispatch } from "react";

import { cn } from "cn";

import { locale, t, timeZone } from "./messages";
import { PowerMenu } from "./PowerMenu";
import { SystemTray } from "./SystemTray";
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
  onLauncher: () => void;
  onLock: () => void;
  onMonitor: () => void;
};

const TAB = "h-6 max-w-44 truncate border border-primary/30 px-2.5 text-[11px] tracking-[0.18em] text-muted-foreground uppercase outline-none hover:border-primary/70 hover:text-foreground focus-visible:border-primary focus-visible:text-foreground";
const TAB_IN_FRONT = "border-primary bg-primary/15 text-foreground shadow-[inset_0_-2px_0_var(--primary)]";

/** The strip at the top: the desktop's mark, a tab for each open window, the date and time, and the way out. */
export function Taskbar({ windows, active, dispatch, outside, onOutside, onLauncher, onLock, onMonitor }: Props) {
  const now = useNow();
  // Orbital lists them by who had the keyboard last; the tabs keep the order the windows were opened in.
  const outsideInOrder = [...outside].sort((a, b) => a.id - b.id);
  return (
    <header id="taskbar" className="relative z-10 flex h-9 flex-none items-center gap-3 border-b border-primary/40 bg-background px-3 font-mono text-xs tracking-[0.18em] uppercase shadow-[0_1px_14px_-2px_var(--primary)]">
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
      <div role="toolbar" className="running flex min-w-0 flex-1 gap-1.5 overflow-hidden">
        {windows.map((win) => (
          <button
            key={win.id}
            type="button"
            aria-pressed={win === active}
            className={cn(TAB, win === active && TAB_IN_FRONT)}
            // The tab of the window in front puts it away; any other brings its window to the front.
            onClick={() => dispatch({ type: win === active ? "minimize" : "focus", id: win.id })}
          >
            {titleOf(win)}
          </button>
        ))}
        {outsideInOrder.map((win) => (
          <button key={`o${win.id}`} type="button" aria-pressed={!active && win.focused && !win.hidden} className={cn(TAB, !active && win.focused && !win.hidden && TAB_IN_FRONT, win.hidden && "border-dashed")} onClick={() => onOutside(win)}>
            {win.title}
          </button>
        ))}
      </div>
      <SystemTray onMonitor={onMonitor} />
      <time dateTime={now.toISOString()} className="clock flex-none text-foreground tabular-nums">
        {now.toLocaleDateString(locale, { timeZone, day: "2-digit", month: "2-digit" })}
        <span className="mx-2 text-primary/60">//</span>
        {now.toLocaleTimeString(locale, { timeZone, hour: "2-digit", minute: "2-digit", hour12: false })}
      </time>
      <PowerMenu prefix="session" onLock={onLock} />
    </header>
  );
}
