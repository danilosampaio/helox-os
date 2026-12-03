import { X } from "lucide-react";

import { t } from "./messages";
import { dismiss, useToasts } from "./notices";

/** The notices of the moment, one under the other below the top strip. */
export function Toasts() {
  const toasts = useToasts();
  return (
    <div role="log" aria-live="polite" aria-label={t.notices} className="pointer-events-none absolute top-12 right-3 z-30 grid w-80 gap-2">
      {toasts.map((toast) => (
        <div key={toast.id} role="status" className="hud-corners pointer-events-auto relative flex items-start gap-2 border border-primary/50 bg-card/95 py-2 pr-1.5 pl-3 text-sm text-foreground shadow-[0_0_18px_-6px_var(--primary)]">
          <p className="min-w-0 flex-1 break-words">{toast.text}</p>
          <button type="button" aria-label={t.close} className="grid size-6 flex-none place-items-center text-muted-foreground outline-none hover:text-foreground focus-visible:text-foreground" onClick={() => dismiss(toast.id)}>
            <X aria-hidden className="size-3.5" />
          </button>
        </div>
      ))}
    </div>
  );
}
