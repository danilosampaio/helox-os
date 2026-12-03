import { cn } from "cn";
import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";

import type { App as AppInfo } from "./apps";
import { Backdrop } from "./Backdrop";
import { Dock } from "./Dock";
import { Launcher } from "./Launcher";
import { LockScreen } from "./LockScreen";
import { t, timeZone } from "./messages";
import { shortcutOf, type Shortcut } from "./shortcuts";
import { sites, sitesByWindow } from "./sites";
import { Toasts } from "./Toasts";
import { notify } from "./notices";
import { useVeiled } from "./veil";
import { dropWebApp, loadWebApps, useApps } from "./webapps";
import { bridge, broker } from "./system";
import { Taskbar } from "./Taskbar";
import { Window } from "./Window";
import { activeWindow, initialState, reduce } from "./windows";

/** The desktop: the strip at the top, the windows over the backdrop, and the dock at the bottom. */
export function App() {
  const [state, dispatch] = useReducer(reduce, initialState);
  const [dragging, setDragging] = useState(false);
  const [choosing, setChoosing] = useState(false);
  const [locked, setLocked] = useState(false);
  const veiled = useVeiled();
  const apps = useApps();
  // What the dock and the app list offer: every app but those that only open for a file.
  const [live, setLive] = useState(false);
  const offered = useMemo(() => apps.filter((app) => !app.hidden && (!app.live || live)), [apps, live]);
  const all = useRef(apps);
  all.current = apps;

  useEffect(() => {
    void loadWebApps();
    void bridge.call<{ live?: boolean }>("sys.info").then((info) => setLive(info.live === true), () => undefined);
    // The window program says where it kept a picture of the screen, or that it could not.
    (window as unknown as { __webdeskShot: (kept: { path?: string }) => void }).__webdeskShot = (kept) => notify(kept.path ? t.shot.saved(kept.path) : t.shot.failed);
  }, []);
  const desktop = useRef<HTMLElement>(null);
  const active = activeWindow(state.windows);
  // Always in the order they were opened: moving a window's element in the page would load its app again.
  const inOpeningOrder = useMemo(() => [...state.windows].sort((a, b) => a.id - b.id), [state.windows]);
  const running = useMemo(() => new Set(state.windows.map((win) => win.app.id)), [state.windows]);

  const lock = useCallback(() => {
    setChoosing(false);
    setLocked(true);
  }, []);

  const launch = useCallback((app: AppInfo, path?: string) => {
    if (!desktop.current) return;
    dispatch({ type: "open", app, path, desktop: { width: desktop.current.clientWidth, height: desktop.current.clientHeight } });
  }, []);

  // What the apps ask of the desktop itself: another app opened for a file, and a name for their window.
  useEffect(() => {
    broker.onOpen = (id, path) => {
      const app = all.current.find((app) => app.id === id);
      if (app) launch(app, path);
    };
    broker.onTitle = (page, title) => {
      for (const frame of document.querySelectorAll<HTMLIFrameElement>("[data-window] iframe")) {
        const id = frame.closest<HTMLElement>("[data-window]")?.dataset.window;
        if (frame.contentWindow === page && id) dispatch({ type: "title", id: Number(id), title });
      }
    };
  }, [launch]);

  // The desktop's key combinations, pressed here or handed over by the page of an app.
  const shortcuts = useRef<(shortcut: Shortcut) => void>(() => undefined);
  shortcuts.current = (shortcut) => {
    if (locked) return;
    const start = (id: AppInfo["id"]) => launch(all.current.find((app) => app.id === id)!);
    if (shortcut === "shot") {
      // Named by the day and the time here, which the window program has no way to know in the machine's zone.
      const when = new Date().toLocaleString("sv-SE", { timeZone }).replace(/[: ]/g, "-");
      if (sitesByWindow()) sites.shot(`${t.shot.name} ${when}.png`);
      else notify(t.shot.failed);
    } else if (shortcut === "lock") lock();
    else if (shortcut === "launcher") setChoosing((now) => !now);
    else if (shortcut === "terminal" || shortcut === "files" || shortcut === "monitor") start(shortcut);
    else if (shortcut === "close" && active) dispatch({ type: "close", id: active.id });
    // Each press brings up the window that has been behind the longest: they all come round.
    else if (shortcut === "switch" && state.windows.length > 1) dispatch({ type: "focus", id: state.windows[0]!.id });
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
    // And by the window program, when the keyboard was in a site of the web browser.
    (window as unknown as { __webdeskKey: (shortcut: Shortcut) => void }).__webdeskKey = (shortcut) => shortcuts.current(shortcut);
    return () => removeEventListener("keydown", onKey, true);
  }, []);

  // A click inside an app's page never reaches this document: the page taking the focus is what tells of it.
  useEffect(() => {
    const onBlur = () => {
      const id = document.activeElement?.closest<HTMLElement>("[data-window]")?.dataset.window;
      if (id) dispatch({ type: "focus", id: Number(id) });
    };
    addEventListener("blur", onBlur);
    return () => removeEventListener("blur", onBlur);
  }, []);

  return (
    // Nothing of the desktop itself is text to select or a thing to drag: only what is inside the apps is.
    <div className="relative flex h-full flex-col bg-[#01060b] select-none [&_*]:[-webkit-user-drag:none]">
      {/* Behind a locked screen nothing can be reached, by pointer or by keyboard. */}
      <div inert={locked} className="contents">
      <Taskbar windows={inOpeningOrder} active={active} dispatch={dispatch} onLauncher={() => setChoosing((now) => !now)} onLock={lock} onMonitor={() => shortcuts.current("monitor")} />
      <main ref={desktop} id="desktop" className={cn("relative min-h-0 flex-1 overflow-hidden", dragging && "select-none [&_iframe]:pointer-events-none")}>
        <Backdrop />
        {inOpeningOrder.map((win) => (
          <Window key={win.id} win={win} zIndex={state.windows.indexOf(win) + 1} active={win === active} desktop={desktop} dispatch={dispatch} onDragging={setDragging} clear={!dragging && !choosing && !locked && !veiled} />
        ))}
        {choosing && <Launcher apps={offered} onClose={() => setChoosing(false)} onLaunch={launch} onDrop={(app) => void dropWebApp(app).catch(() => undefined)} />}
        <Toasts />
      </main>
      <Dock apps={offered} running={running} onLaunch={launch} />
      </div>
      {locked && <LockScreen onUnlock={() => setLocked(false)} />}
    </div>
  );
}
