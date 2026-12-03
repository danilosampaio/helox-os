import { cn } from "cn";
import { Copy, Minus, Square, X } from "lucide-react";
import { memo, useEffect, useRef, type Dispatch, type PointerEvent as ReactPointerEvent, type RefObject } from "react";

import { Browser } from "./Browser";
import { Button } from "./components/ui/button";
import { t } from "./messages";
import { broker } from "./system";
import { MIN_HEIGHT, MIN_WIDTH, titleOf, type Action, type Rect, type WindowState } from "./windows";

type Props = {
  win: WindowState;
  zIndex: number;
  active: boolean;
  desktop: RefObject<HTMLElement | null>;
  dispatch: Dispatch<Action>;
  /** Told while the window follows the pointer: the pages of the apps must not swallow the movement. */
  onDragging: (dragging: boolean) => void;
  /** Whether nothing of the desktop is over the windows, so that a site may be shown in this one. */
  clear: boolean;
};

const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), max);

/** One window of the desktop: a title bar to drag and to act on, and the page of its app. */
export const Window = memo(function Window({ win, zIndex, active, desktop, dispatch, onDragging, clear }: Props) {
  const { id, rect } = win;
  const page = useRef<Window | null>(null);
  const frame = useRef<HTMLIFrameElement | null>(null);
  const inFront = active && !win.minimized;

  // The keyboard goes to the window in front: otherwise it stays on the icon or the button that opened it.
  useEffect(() => {
    if (inFront) frame.current?.contentWindow?.focus();
  }, [inFront]);

  // When the window goes away, so does what its page had open in the system.
  useEffect(() => () => void (page.current && broker.release(page.current)), []);

  /** Follows the pointer from a press until it is let go, moving or resizing the window. */
  const follow = (kind: "move" | "resize") => (down: ReactPointerEvent<HTMLElement>) => {
    if ((down.target as HTMLElement).closest("button") || win.maximized || !desktop.current) return;
    const handle = down.currentTarget;
    const { clientX, clientY } = down;
    const { clientWidth, clientHeight } = desktop.current;
    handle.setPointerCapture(down.pointerId);
    onDragging(true);
    const onMove = (event: PointerEvent) => {
      const dx = event.clientX - clientX;
      const dy = event.clientY - clientY;
      const next: Rect =
        kind === "move"
          ? // The title bar stays within reach, wherever the window is dragged to.
            { ...rect, x: clamp(rect.x + dx, 40 - rect.width, clientWidth - 40), y: clamp(rect.y + dy, 0, clientHeight - 32) }
          : { ...rect, width: Math.max(rect.width + dx, MIN_WIDTH), height: Math.max(rect.height + dy, MIN_HEIGHT) };
      dispatch({ type: "place", id, rect: next });
    };
    const stop = () => {
      handle.removeEventListener("pointermove", onMove);
      onDragging(false);
    };
    handle.addEventListener("pointermove", onMove);
    handle.addEventListener("pointerup", stop, { once: true });
    handle.addEventListener("pointercancel", stop, { once: true });
  };

  return (
    <section
      role="dialog"
      aria-label={titleOf(win)}
      data-window={id}
      data-app={win.app.id}
      hidden={win.minimized}
      onPointerDownCapture={() => dispatch({ type: "focus", id })}
      style={{ left: rect.x, top: rect.y, width: rect.width, height: rect.height, zIndex }}
      className={cn(
        "window hud-corners absolute flex flex-col bg-card text-card-foreground ring-1 ring-primary/30 shadow-[0_0_0_1px_#000,0_10px_30px_#000a]",
        active && "active ring-primary/80 shadow-[0_0_0_1px_#000,0_0_26px_-4px_var(--primary)]",
        win.maximized && "left-0! top-0! h-full! w-full!",
        win.minimized && "hidden",
      )}
    >
      <header
        className={cn(
          "titlebar flex h-8 flex-none cursor-move touch-none items-center gap-0.5 border-b border-primary/30 bg-muted pr-1 pl-3 text-muted-foreground select-none",
          active && "bg-[linear-gradient(90deg,rgb(34_227_255/22%),transparent_70%)] text-primary",
        )}
        onPointerDown={follow("move")}
        onDoubleClick={(event) => {
          if (!(event.target as HTMLElement).closest("button")) dispatch({ type: "toggleMaximized", id });
        }}
      >
        <span className="title flex-1 truncate font-mono text-xs font-semibold tracking-[0.2em] uppercase">{titleOf(win)}</span>
        <Button variant="ghost" size="icon-sm" data-action="minimize" aria-label={t.minimize} title={t.minimize} onClick={() => dispatch({ type: "minimize", id })}>
          <Minus />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          data-action="maximize"
          aria-label={win.maximized ? t.restore : t.maximize}
          title={win.maximized ? t.restore : t.maximize}
          onClick={() => dispatch({ type: "toggleMaximized", id })}
        >
          {win.maximized ? <Copy /> : <Square />}
        </Button>
        <Button variant="ghost" size="icon-sm" className="hover:bg-destructive hover:text-black" data-action="close" aria-label={t.close} title={t.close} onClick={() => dispatch({ type: "close", id })}>
          <X />
        </Button>
      </header>
      {win.app.id === "browser" || win.app.site ? (
        <Browser id={id} home={win.app.site} rect={rect} maximized={win.maximized} shown={inFront && clear} onTitle={(title) => dispatch({ type: "title", id, title })} />
      ) : (
      <iframe
        ref={frame}
        title={win.app.title}
        // The address is the one the window was opened with: a later change of it would load the page again.
        src={win.path === undefined ? win.app.url : `${win.app.url}&path=${encodeURIComponent(win.path)}`}
        className="min-h-0 w-full flex-1 border-0 bg-background"
        onLoad={(event) => {
          page.current = event.currentTarget.contentWindow;
          if (inFront) event.currentTarget.contentWindow?.focus();
        }}
      />
      )}
      {!win.maximized && <div aria-hidden className="resize absolute right-0 bottom-0 size-4 cursor-nwse-resize touch-none" onPointerDown={follow("resize")} />}
    </section>
  );
});
