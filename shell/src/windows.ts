import type { App } from "./apps";

export type Rect = { x: number; y: number; width: number; height: number };
/** `path` is the file the window was opened for, when there is one; `title` what its page asked to be called. */
export type WindowState = { id: number; app: App; rect: Rect; minimized: boolean; maximized: boolean; path?: string; title?: string };

/** `windows` is in stacking order: the last one is on top. */
export type State = { windows: WindowState[]; nextId: number };

export type Action =
  | { type: "open"; app: App; path?: string; desktop: { width: number; height: number } }
  | { type: "title"; id: number; title: string }
  | { type: "focus" | "minimize" | "close" | "toggleMaximized"; id: number }
  | { type: "place"; id: number; rect: Rect };

export const MIN_WIDTH = 240;
export const MIN_HEIGHT = 160;
export const initialState: State = { windows: [], nextId: 1 };

/** The window in front: the topmost one that is not put away. */
export function activeWindow(windows: readonly WindowState[]): WindowState | undefined {
  return windows.findLast((w) => !w.minimized);
}

/** What a window is called: its app, with what its page says it holds before it. A site kept as an app is
 *  called by the name it was kept under, whatever page of it is open. */
export const titleOf = (win: WindowState) => (win.title && !win.app.site ? `${win.title} · ${win.app.title}` : win.app.title);

const change = (state: State, id: number, patch: Partial<WindowState>): State => ({
  ...state,
  windows: state.windows.map((w) => (w.id === id ? { ...w, ...patch } : w)),
});

export function reduce(state: State, action: Action): State {
  switch (action.type) {
    case "open": {
      // Each new window opens a little below and to the right of the one before.
      const offset = 32 + ((state.nextId - 1) % 8) * 28;
      const rect = {
        x: offset + 40,
        y: offset,
        width: Math.min(action.app.width, action.desktop.width - 16),
        height: Math.min(action.app.height, action.desktop.height - 16),
      };
      const opened = { id: state.nextId, app: action.app, path: action.path, rect, minimized: false, maximized: false };
      return { windows: [...state.windows, opened], nextId: state.nextId + 1 };
    }
    case "focus": {
      const win = state.windows.find((w) => w.id === action.id);
      if (!win) return state;
      if (activeWindow(state.windows) === win) return state;
      return { ...state, windows: [...state.windows.filter((w) => w !== win), { ...win, minimized: false }] };
    }
    case "minimize":
      return change(state, action.id, { minimized: true });
    case "close":
      return { ...state, windows: state.windows.filter((w) => w.id !== action.id) };
    case "toggleMaximized": {
      const win = state.windows.find((w) => w.id === action.id);
      return win ? change(state, action.id, { maximized: !win.maximized }) : state;
    }
    case "place":
      return change(state, action.id, { rect: action.rect });
    case "title":
      return change(state, action.id, { title: action.title || undefined });
  }
}
