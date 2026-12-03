import { cn } from "cn";
import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";

import type { App as AppInfo } from "./apps";
import { Backdrop } from "./Backdrop";
import { Dock } from "./Dock";
import { Taskbar } from "./Taskbar";
import { Window } from "./Window";
import { activeWindow, initialState, reduce } from "./windows";

/** The desktop: the strip at the top, the windows over the backdrop, and the dock at the bottom. */
export function App() {
  const [state, dispatch] = useReducer(reduce, initialState);
  const [dragging, setDragging] = useState(false);
  const desktop = useRef<HTMLElement>(null);
  const active = activeWindow(state.windows);
  // Always in the order they were opened: moving a window's element in the page would load its app again.
  const inOpeningOrder = useMemo(() => [...state.windows].sort((a, b) => a.id - b.id), [state.windows]);
  const running = useMemo(() => new Set(state.windows.map((win) => win.app.id)), [state.windows]);

  const launch = useCallback((app: AppInfo) => {
    if (!desktop.current) return;
    dispatch({ type: "open", app, desktop: { width: desktop.current.clientWidth, height: desktop.current.clientHeight } });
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
    <div className="flex h-full flex-col bg-[#01060b] select-none [&_*]:[-webkit-user-drag:none]">
      <Taskbar windows={inOpeningOrder} active={active} dispatch={dispatch} />
      <main ref={desktop} id="desktop" className={cn("relative min-h-0 flex-1 overflow-hidden", dragging && "select-none [&_iframe]:pointer-events-none")}>
        <Backdrop />
        {inOpeningOrder.map((win) => (
          <Window key={win.id} win={win} zIndex={state.windows.indexOf(win) + 1} active={win === active} desktop={desktop} dispatch={dispatch} onDragging={setDragging} />
        ))}
      </main>
      <Dock running={running} onLaunch={launch} />
    </div>
  );
}
