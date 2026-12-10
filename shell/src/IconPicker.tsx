import { FLUENT } from "./fluent";
import { chooseIcon } from "./icons";
import { t } from "./messages";
import { useVeil } from "./veil";

/**
 * The icons of the set, to choose one for an app of the dock (a press of the right button on its icon
 * opens this): a panel over the dock, drawn over whatever window is in use. A press on an icon takes it,
 * "the usual one" gives the app back the icon it came with, and a press anywhere else closes the panel.
 */
export function IconPicker({ app, title, now, onClose }: { app: string; title: string; now: string; onClose: () => void }) {
  useVeil(true, onClose);
  return (
    <div data-over-windows className="fixed inset-0 z-50" onPointerDown={(pressed) => pressed.target === pressed.currentTarget && onClose()} onContextMenu={(asked) => asked.preventDefault()}>
      <div role="dialog" aria-label={t.dockIcon.title(title)} className="hud-corners absolute bottom-32 left-1/2 grid w-[44rem] -translate-x-1/2 gap-2 border border-primary/50 bg-card p-3 shadow-[0_0_14px_-8px_var(--primary)]">
        <div className="flex items-center justify-between font-mono text-xs tracking-[0.14em] text-primary uppercase">
          <span>{t.dockIcon.title(title)}</span>
          <button type="button" className="border border-primary/30 px-3 py-1 text-muted-foreground outline-none hover:border-primary hover:text-foreground" onClick={() => (chooseIcon(app, null), onClose())}>
            {t.dockIcon.usual}
          </button>
        </div>
        <div className="grid max-h-72 grid-cols-[repeat(16,minmax(0,1fr))] gap-1 overflow-y-auto pr-1">
          {FLUENT.map((icon) => (
            <button
              key={icon}
              type="button"
              title={icon}
              aria-label={icon}
              aria-pressed={icon === now}
              className={`grid aspect-square place-items-center border outline-none hover:border-primary hover:bg-primary/15 ${icon === now ? "border-primary bg-primary/15" : "border-transparent"}`}
              onClick={() => (chooseIcon(app, icon), onClose())}
            >
              <img alt="" src={`icons/fluent/${icon}.svg`} draggable={false} loading="lazy" className="size-7" />
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
