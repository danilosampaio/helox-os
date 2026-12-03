import { Lock } from "lucide-react";
import { useEffect, useRef, useState, type FormEvent } from "react";

import { Backdrop } from "./Backdrop";
import { errorText, t } from "./messages";
import { bridge } from "./system";

/**
 * The locked screen: everything open stays as it is behind it, out of sight and out of reach, until the
 * password of whoever is signed in is given. The page only asks; root is who checks.
 */
export function LockScreen({ onUnlock }: { onUnlock: () => void }) {
  const [password, setPassword] = useState("");
  const [checking, setChecking] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);

  // The keyboard stays here, whatever had it and whatever takes it afterwards: the menu that locked the
  // screen, for one, hands it back to its own button once it has closed. Looked at a few times a second,
  // since what takes it does not always take it from this field.
  useEffect(() => {
    if (checking) return;
    const keep = () => document.activeElement !== field.current && field.current?.focus();
    keep();
    const timer = setInterval(keep, 250);
    // And at any key: one pressed in between is typed into the field all the same.
    addEventListener("keydown", keep, true);
    return () => {
      clearInterval(timer);
      removeEventListener("keydown", keep, true);
    };
  }, [checking]);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (checking) return;
    setChecking(true);
    setFailure(null);
    bridge.call<boolean>("session.check", { password }).then(
      (right) => {
        if (right) return onUnlock();
        setChecking(false);
        setPassword("");
        setFailure(t.lock.wrong);
      },
      (error: { code?: string }) => {
        // A desktop started by hand, with nobody to check a password: there is nothing to lock it with.
        if (error?.code === "unsupported" || error?.code === "unavailable") return onUnlock();
        setChecking(false);
        setFailure(errorText(error));
      },
    );
  };

  return (
    <div role="dialog" aria-modal aria-label={t.lock.title} className="absolute inset-0 z-50 bg-[#01060b]">
      <Backdrop />
      <form onSubmit={submit} className="hud-corners absolute bottom-16 left-1/2 flex -translate-x-1/2 items-end gap-3 border border-primary/30 bg-card/90 px-5 py-4">
        <Lock aria-hidden className="mb-2.5 size-4 text-primary" />
        <label className="grid gap-1.5 font-mono text-[11px] tracking-[0.2em] text-muted-foreground uppercase">
          {t.login.password}
          <input
            ref={field}
            type="password"
            autoComplete="current-password"
            disabled={checking}
            className="h-9 w-56 border border-primary/40 bg-background/80 px-3 font-mono text-sm text-foreground outline-none select-text focus-visible:border-primary focus-visible:shadow-[0_0_12px_-2px_var(--primary)] disabled:opacity-60"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
          />
        </label>
        <button type="submit" disabled={checking} className="h-9 border border-primary bg-primary/15 px-5 font-mono text-xs font-semibold tracking-[0.2em] text-foreground uppercase outline-none hover:bg-primary/30 focus-visible:bg-primary/30 disabled:opacity-60">
          {checking ? t.login.checking : t.lock.unlock}
        </button>
        <p role="alert" className="absolute inset-x-0 -bottom-8 text-center font-mono text-xs tracking-[0.1em] text-destructive">
          {failure}
        </p>
      </form>
    </div>
  );
}
