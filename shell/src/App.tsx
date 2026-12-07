import { cn } from "cn";
import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";

import { APPS, type App as AppInfo } from "./apps";
import { Backdrop } from "./Backdrop";
import { Dock } from "./Dock";
import { Launcher } from "./Launcher";
import { LockScreen } from "./LockScreen";
import { t, timeZone } from "./messages";
import { shortcutOf, type Shortcut } from "./shortcuts";
import { Toasts } from "./Toasts";
import { notify } from "./notices";
import { openApp, useOpenedApps, useOutsideWindows } from "./outside";
import { hasProgram, program } from "./program";
import { useVeiled } from "./veil";
import { bridge, broker } from "./system";
import { Taskbar } from "./Taskbar";
import { Window } from "./Window";
import { type Action, activeWindow, initialState, reduce } from "./windows";

/** The desktop: the strip at the top, the windows over the backdrop, and the dock at the bottom. */
export function App() {
  const [state, dispatch] = useReducer(reduce, initialState);
  const [dragging, setDragging] = useState(false);
  const [choosing, setChoosing] = useState(false);
  const [locked, setLocked] = useState(false);
  const veiled = useVeiled();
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
  const offered = useMemo(() => APPS.filter((app) => !app.live || live), [live]);

  useEffect(() => {
    void bridge.call<{ live?: boolean }>("sys.info").then((info) => setLive(info.live === true), () => undefined);
    // The window program says where it kept a picture of the screen, or that it could not.
    (window as unknown as { __webdeskShot: (kept: { path?: string }) => void }).__webdeskShot = (kept) => notify(kept.path ? t.shot.saved(kept.path) : t.shot.failed);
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
  // it is drawn too).
  useEffect(() => {
    if (!hasProgram() || !veiled) return;
    let seen = "";
    let told = "";
    let frame = 0;
    const look = () => {
      const places = [...document.querySelectorAll("[data-radix-popper-content-wrapper] > *")]
        .map((menu) => menu.getBoundingClientRect())
        .filter((place) => place.bottom > 0 && place.width > 0)
        .map((place) => [Math.floor(place.left) - 2, Math.floor(place.top) - 2, Math.ceil(place.width) + 4, Math.ceil(place.height) + 4].join(" "))
        .join(" ");
      if (places === seen && places !== told) program.over((told = places));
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

  const lock = useCallback(() => {
    setChoosing(false);
    setLocked(true);
  }, []);

  const launch = useCallback((app: AppInfo) => {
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
  const toOutside = useCallback((id: number, deed: "focus" | "hide" | "close") => {
    setBehind(true);
    program.window(id, deed);
  }, []);

  // The desktop's key combinations, pressed here or handed over by the page of an app.
  const shortcuts = useRef<(shortcut: Shortcut) => void>(() => undefined);
  shortcuts.current = (shortcut) => {
    if (locked) return;
    const start = (id: AppInfo["id"]) => launch(APPS.find((app) => app.id === id)!);
    if (shortcut === "shot") {
      // Named by the day and the time here, which the window program has no way to know in the machine's zone.
      const when = new Date().toLocaleString("sv-SE", { timeZone }).replace(/[: ]/g, "-");
      if (hasProgram()) program.shot(`${t.shot.name} ${when}.png`);
      else notify(t.shot.failed);
    } else if (shortcut === "lock") lock();
    else if (shortcut === "launcher") setChoosing((now) => !now);
    else if (shortcut === "terminal" || shortcut === "files" || shortcut === "monitor") start(shortcut);
    else if (shortcut === "close" && inUse) toOutside(inUse.id, "close");
    else if (shortcut === "close" && !behind && active) dispatch({ type: "close", id: active.id });
    else if (shortcut === "switch") {
      // Each press brings up the window left alone the longest, of either kind: they all come round.
      const others = [
        ...outside.map((win) => ({ key: `o${win.id}`, go: () => toOutside(win.id, "focus") })),
        ...state.windows.map((win) => ({ key: `p${win.id}`, go: () => act({ type: "focus", id: win.id }) })),
      ].filter((window) => window.key !== inUseKey);
      const at = (key: string) => used.current.at.get(key) ?? 0;
      others.sort((a, b) => at(a.key) - at(b.key))[0]?.go();
    }
  };
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const shortcut = shortcutOf(event);
      if (!shortcut) return;
      event.preventDefault();
      shortcuts.current(shortcut);
    };
    addEventListener("keydown", onKey, true);
    broker.onShortcut = (shortcut) => shortcuts.current(shortcut);
    return () => removeEventListener("keydown", onKey, true);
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
    <div className="relative flex h-full flex-col bg-[#01060b] select-none [&_*]:[-webkit-user-drag:none]">
      {/* Behind a locked screen nothing can be reached, by pointer or by keyboard. */}
      <div inert={locked} className="contents">
      <Taskbar windows={inOpeningOrder} active={behind ? undefined : active} dispatch={act} outside={outside} onOutside={(win) => toOutside(win.id, win.focused && !win.hidden ? "hide" : "focus")} onLauncher={() => setChoosing((now) => !now)} onLock={lock} onMonitor={() => shortcuts.current("monitor")} />
      <main ref={desktop} id="desktop" className={cn("relative min-h-0 flex-1 overflow-hidden", dragging && "select-none [&_iframe]:pointer-events-none")}>
        <Backdrop />
        {inOpeningOrder.map((win) => (
          <Window key={win.id} win={win} zIndex={state.windows.indexOf(win) + 1} active={win === active} desktop={desktop} dispatch={act} onDragging={setDragging} />
        ))}
        {choosing && <Launcher apps={offered} onClose={() => setChoosing(false)} onLaunch={launch} />}
        <Toasts />
      </main>
      <Dock apps={offered} running={running} onLaunch={launch} />
      </div>
      {locked && <LockScreen onUnlock={() => setLocked(false)} />}
    </div>
  );
}
