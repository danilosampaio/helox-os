import { cn } from "cn";
import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";

import { APPS, type App as AppInfo } from "./apps";
import { useInstalledApps } from "./installed";
import { Backdrop } from "./Backdrop";
import { CaptureNote } from "./CaptureNote";
import { Dock } from "./Dock";
import { Launcher } from "./Launcher";
import { LockScreen } from "./LockScreen";
import { t, timeZone } from "./messages";
import { useReading, type Stats } from "./meters";
import { useNetwork } from "./network";
import { shortcutOf, type Shortcut } from "./shortcuts";
import { Toasts } from "./Toasts";
import { notify } from "./notices";
import { openApp, useOpenedApps, useOutsideWindows } from "./outside";
import { isCovered, isWebAppWindow } from "./windowlist";
import { hasProgram, program } from "./program";
import { useVeiled } from "./veil";
import { bridge, broker } from "./system";
import { Switcher, type Switched } from "./Switcher";
import { Taskbar } from "./Taskbar";
import { Window } from "./Window";
import { type Action, activeWindow, initialState, reduce, titleOf } from "./windows";

/** The desktop: the strip at the top, the windows over the backdrop, and the dock at the bottom. */
export function App() {
  const [state, dispatch] = useReducer(reduce, initialState);
  const [dragging, setDragging] = useState(false);
  const [choosing, setChoosing] = useState(false);
  const [locked, setLocked] = useState(false);
  // Alt+Tab while Alt is held: the windows it goes round, and the one it is at (see Switcher.tsx).
  const [switching, setSwitching] = useState<{ items: Switched[]; index: number } | null>(null);
  const switchingNow = useRef(switching);
  switchingNow.current = switching;
  const veiled = useVeiled();
  // The machine's figures, asked for once and shown twice: in the strip's meters and on the wall.
  const { reading } = useReading((method, params) => bridge.call<Stats>(method, params), false);
  const network = useNetwork();
  // The apps that are programs of their own have their windows over the desktop, and so over the windows
  // of the desktop's own apps. Whichever kind was opened or chosen last is the one in front: the desktop
  // comes in front of the others' windows for its own, and goes back behind when one of theirs is opened.
  const [behind, setBehind] = useState(true);
  const act = useCallback((action: Action) => {
    if (action.type === "open" || action.type === "focus") setBehind(false);
    dispatch(action);
  }, []);
  // What the dock and the app list offer: every app, the installer only while the system runs from a stick.
  const [live, setLive] = useState(false);
  const own = useMemo(() => APPS.filter((app) => !app.live || live), [live]);
  // After them, the apps that packages installed (see installed.ts).
  const installed = useInstalledApps();
  const offered = useMemo(() => [...own, ...installed], [own, installed]);

  // Asked again until the bridge answers: at sign-in the page can be up before the bridge listens, and a
  // call then fails at once (the installer's icon was missing for the whole session).
  useEffect(() => {
    let tries = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = () =>
      void bridge.call<{ live?: boolean }>("sys.info").then(
        (info) => setLive(info.live === true),
        () => {
          if (++tries < 30) timer = setTimeout(ask, 2000);
        },
      );
    ask();
    return () => clearTimeout(timer);
  }, []);
  const desktop = useRef<HTMLElement>(null);
  const active = activeWindow(state.windows);
  // Always in the order they were opened: moving a window's element in the page would load its app again.
  const inOpeningOrder = useMemo(() => [...state.windows].sort((a, b) => a.id - b.id), [state.windows]);
  // The windows outside the page, of the programs and of the desktop's own apps (see outside.ts).
  const outside = useOutsideWindows();
  const openedApps = useOpenedApps();
  const running = useMemo(() => new Set([...state.windows.map((win) => win.app.id), ...[...openedApps.values()].map((window) => window.app.id)]), [state.windows, openedApps]);
  // When each window last was the one in use, for Alt+Tab to bring up the one left alone the longest.
  const used = useRef({ at: new Map<string, number>(), tick: 0 });
  const outsideNow = useRef(outside);
  // Nobody sees the desktop under a window as large as the screen that lets nothing show through (the
  // browser; not the terminal, which one can see through). What moves on the desktop then stops: the
  // dock's cloth, the turning rings, the gauges of the backdrop. Drawn without a graphics card, they took
  // seven tenths of a processor for a picture no one could see. The top strip is always in sight and goes
  // on; so does everything while the desktop shows something over the windows (the dock called up, a
  // panel), but for Alt+Tab: dimmed under the windows to choose among, the backdrop stands still for the
  // second it is up, and every frame the windows move in is drawn sooner.
  const covered = isCovered(outside, veiled) || switching !== null;
  useEffect(() => void document.documentElement.classList.toggle("covered", covered), [covered]);
  const backdrop = useRef({ reading, network });
  if (!covered) backdrop.current = { reading, network };
  outsideNow.current = outside;
  const inUse = behind || !active ? outside.find((win) => win.focused && !win.hidden) : undefined;
  const inUseKey = inUse ? `o${inUse.id}` : !behind && active ? `p${active.id}` : undefined;
  useEffect(() => {
    if (inUseKey) used.current.at.set(inUseKey, ++used.current.tick);
  }, [inUseKey]);

  // In front of every window too for what the desktop shows over everything: the app list, the lock.
  const front = choosing || locked || (!behind && active !== undefined);
  // The desktop took the keyboard to show such a thing, or a menu: when that is over, the window that
  // had the keyboard gets it again.
  const lastInUse = useRef<number | undefined>(undefined);
  if (!front && inUse) lastInUse.current = inUse.id;
  // A press on the strip gives the desktop the keyboard, and the list of windows then names none as in
  // use: the strip goes on showing the one that was, or the buttons it has for that window would be gone
  // before the press on one of them is over (the close button then did nothing, now and then). A press
  // on the wall itself is the person turning away from the window.
  const shown = inUse ?? (behind || !active ? outside.find((win) => win.id === lastInUse.current && !win.hidden) : undefined);
  const backToUse = () => {
    const back = lastInUse.current;
    if (behind && back !== undefined && outsideNow.current.some((win) => win.id === back && !win.hidden)) program.window(back, "focus");
  };
  useEffect(() => {
    if (!hasProgram()) return;
    program.front(front);
    if (!front) backToUse();
  }, [front]);
  // A menu or a panel of the strip does not bring the whole desktop in front, which would hide the
  // window in use: only where the menu is, the desktop is drawn over the windows. Where that is, is
  // looked at for as long as it is open, and told once it has stayed the same for a moment (by then
  // it is drawn too). The page's measure is not the screen's (the page is enlarged on a dense
  // screen): the page's width goes first, for the window program to work the places out from.
  useEffect(() => {
    if (!hasProgram() || !veiled) return;
    let seen = "";
    let told = "";
    let frame = 0;
    const look = () => {
      const places = [...document.querySelectorAll("[data-radix-popper-content-wrapper] > *, [data-over-windows]")]
        .map((menu) => menu.getBoundingClientRect())
        .filter((place) => place.bottom > 0 && place.width > 0)
        .map((place) => [place.left, place.top, place.width, place.height].map((number) => number.toFixed(2)).join(" "))
        .join(" ");
      if (places === seen && places !== told) {
        told = places;
        program.over(places && `${document.documentElement.getBoundingClientRect().width.toFixed(2)} ${places}`);
      }
      seen = places;
      frame = requestAnimationFrame(look);
    };
    look();
    return () => {
      cancelAnimationFrame(frame);
      program.over("");
      // Not when it was closed by the person's turning to another window: that one has the keyboard.
      if (document.hasFocus()) backToUse();
    };
  }, [veiled]);

  // A press on the strip's buttons for the screen took the keyboard from the window in use: it gets the
  // keyboard back first, so that the picture is of the screen as it was.
  const capture = (what: "shot" | "record") => {
    backToUse();
    setTimeout(() => program.capture(what), 200);
  };

  const lock = useCallback(() => {
    setChoosing(false);
    setLocked(true);
  }, []);

  const launch = useCallback((app: AppInfo) => {
    if (app.entry) {
      setBehind(true);
      // A site installed as an app has one window, named after the page and then "NAME in Firefox": there already,
      // it is brought up.
      const open = app.entry.startsWith("webapp-") && outsideNow.current.find((win) => isWebAppWindow(win.title, app.title));
      if (open) {
        program.window(open.id, "focus");
        return;
      }
      void bridge.call("app.open", { entry: app.entry }).catch(() => notify(t.appFailed(app.title)));
      return;
    }
    if (app.native) {
      setBehind(true);
      // Firefox is one program whatever the number of its windows, and a second start of it only says
      // that it is running already: its window, named after the page and then the browser, is brought up.
      const there = app.native === "browser" && outsideNow.current.find((win) => /(^|— )(Nightly|Mozilla Firefox|Firefox)$/.test(win.title));
      if (there) {
        program.window(there.id, "focus");
        return;
      }
      void bridge.call("app.start", { name: app.native }).catch(() => notify(t.appFailed(app.title)));
      return;
    }
    // The desktop's own apps have windows of their own where the window program is there to open them.
    if (hasProgram() && app.url) {
      setBehind(true);
      openApp(app);
      return;
    }
    if (!desktop.current) return;
    act({ type: "open", app, desktop: { width: desktop.current.clientWidth, height: desktop.current.clientHeight } });
  }, []);

  // What a framed app asks of the desktop itself: a name for its window.
  useEffect(() => {
    broker.onTitle = (page, title) => {
      for (const frame of document.querySelectorAll<HTMLIFrameElement>("[data-window] iframe")) {
        const id = frame.closest<HTMLElement>("[data-window]")?.dataset.window;
        if (frame.contentWindow === page && id) dispatch({ type: "title", id: Number(id), title });
      }
    };
  }, []);

  // One of the windows outside the page, chosen in the strip or by Alt+Tab: the desktop goes behind them.
  const toOutside = useCallback((id: number, deed: "focus" | "hide" | "close" | "max") => {
    setBehind(true);
    program.window(id, deed);
    // Made larger or smaller from the strip, it is still the window in use: the keyboard goes back to it.
    if (deed === "max") program.window(id, "focus");
  }, []);

  // The desktop's key combinations, pressed here or handed over by the page of an app.
  const shortcuts = useRef<(shortcut: Shortcut) => void>(() => undefined);
  shortcuts.current = (shortcut) => {
    if (locked) return;
    const start = (id: AppInfo["id"]) => launch(APPS.find((app) => app.id === id)!);
    if (shortcut === "shot") {
      if (hasProgram()) program.capture("shot");
      else notify(t.shot.failed);
    } else if (shortcut === "lock") lock();
    else if (shortcut === "launcher") setChoosing((now) => !now);
    else if (shortcut === "terminal" || shortcut === "files" || shortcut === "monitor") start(shortcut);
    else if (shortcut === "close" && inUse) toOutside(inUse.id, "close");
    else if (shortcut === "close" && !behind && active) dispatch({ type: "close", id: active.id });
    else if (shortcut === "switch") {
      // The first press shows the windows of either kind, the one in use first and the others as they
      // were last used, and stands at the one used before it; each further press goes one on. Letting
      // go of Alt brings up the one it stands at (below).
      if (switching) {
        setSwitching({ items: switching.items, index: (switching.index + 1) % switching.items.length });
        return;
      }
      const at = (key: string) => (key === inUseKey ? Infinity : (used.current.at.get(key) ?? 0));
      const items: Switched[] = [
        ...outside.map((win) => ({ key: `o${win.id}`, title: win.title, go: () => toOutside(win.id, "focus") })),
        ...state.windows.map((win) => ({ key: `p${win.id}`, title: titleOf(win), go: () => act({ type: "focus", id: win.id }) })),
      ].sort((a, b) => at(b.key) - at(a.key));
      if (items.length > 1) setSwitching({ items, index: inUseKey ? 1 : 0 });
      else items[0]?.go();
    }
  };
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const shortcut = shortcutOf(event);
      if (!shortcut) return;
      event.preventDefault();
      shortcuts.current(shortcut);
    };
    // Alt let go ends Alt+Tab at the window it stands at; Escape ends it where it began.
    const onKeyUp = (event: KeyboardEvent) => {
      const now = switchingNow.current;
      if (!now || event.key !== "Alt") return;
      setSwitching(null);
      now.items[now.index]?.go();
    };
    const onEscape = (event: KeyboardEvent) => {
      if (switchingNow.current && event.key === "Escape") setSwitching(null);
    };
    addEventListener("keydown", onKey, true);
    addEventListener("keydown", onEscape, true);
    addEventListener("keyup", onKeyUp, true);
    broker.onShortcut = (shortcut) => shortcuts.current(shortcut);
    return () => {
      removeEventListener("keydown", onKey, true);
      removeEventListener("keydown", onEscape, true);
      removeEventListener("keyup", onKeyUp, true);
    };
  }, []);

  // A click inside an app's page never reaches this document: the page taking the focus is what tells of it.
  useEffect(() => {
    const onBlur = () => {
      const id = document.activeElement?.closest<HTMLElement>("[data-window]")?.dataset.window;
      if (id) act({ type: "focus", id: Number(id) });
    };
    addEventListener("blur", onBlur);
    return () => removeEventListener("blur", onBlur);
  }, []);

  return (
    // Nothing of the desktop itself is text to select or a thing to drag: only what is inside the apps is.
    <div className="hud-wall relative flex h-full flex-col select-none [&_*]:[-webkit-user-drag:none]">
      {/* Behind a locked screen nothing can be reached, by pointer or by keyboard. */}
      <div inert={locked} className="contents">
      <Taskbar windows={inOpeningOrder} active={behind ? undefined : active} dispatch={act} outside={outside} onOutside={(win) => toOutside(win.id, win.focused && !win.hidden ? "hide" : "focus")} onWindow={toOutside} shown={shown} onLauncher={() => setChoosing((now) => !now)} onLock={lock} onMonitor={() => shortcuts.current("monitor")} onCapture={capture} reading={reading} network={network} />
      <main
        ref={desktop}
        id="desktop"
        className={cn("relative min-h-0 flex-1 overflow-hidden", dragging && "select-none [&_iframe]:pointer-events-none")}
        onPointerDown={(event) => {
          if (event.target === event.currentTarget) lastInUse.current = undefined;
        }}
      >
        <Backdrop reading={backdrop.current.reading} network={backdrop.current.network} />
        {inOpeningOrder.map((win) => (
          <Window key={win.id} win={win} zIndex={state.windows.indexOf(win) + 1} active={win === active} desktop={desktop} dispatch={act} onDragging={setDragging} />
        ))}
        {choosing && <Launcher apps={offered} onClose={() => setChoosing(false)} onLaunch={launch} />}
        <Toasts />
        <CaptureNote />
        {switching && <Switcher items={switching.items} index={switching.index} />}
      </main>
      <Dock apps={offered} installedFrom={own.length} running={running} onLaunch={launch} covered={covered} />
      </div>
      {locked && <LockScreen onUnlock={() => setLocked(false)} />}
    </div>
  );
}
