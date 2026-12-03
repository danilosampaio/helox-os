import { useEffect, useRef, useState, type FormEvent } from "react";
import { createRoot } from "react-dom/client";

import { Backdrop } from "./Backdrop";
import { errorText, language, t } from "./messages";
import { PowerMenu } from "./PowerMenu";
import { bridge } from "./system";

type Stage = "asking" | "checking" | "entering";
const LAST_USER = "webdesk-last-user";

/**
 * The sign-in screen: a name, a password, and the way to restart or shut down. The page only asks; the
 * bridge beside it, started for this screen alone, is what checks, and the session starts once it says yes.
 */
function Login() {
  const [user, setUser] = useState(() => localStorage.getItem(LAST_USER) ?? "user");
  const [password, setPassword] = useState("");
  const [stage, setStage] = useState<Stage>("asking");
  const [failure, setFailure] = useState<string | null>(null);
  const passwordField = useRef<HTMLInputElement>(null);

  // A field that cannot be typed in while the check runs loses the keyboard: it gets it back for the next try.
  useEffect(() => {
    if (stage === "asking") passwordField.current?.focus();
  }, [stage]);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (stage !== "asking") return;
    setStage("checking");
    setFailure(null);
    bridge.call("greeter.login", { user: user.trim(), password }).then(
      () => {
        localStorage.setItem(LAST_USER, user.trim());
        // Nothing more to do here: this screen is taken away and the desktop put in its place.
        setStage("entering");
      },
      (error: { code?: string }) => {
        setStage("asking");
        setPassword("");
        setFailure(error?.code === "denied" ? t.login.wrong : errorText(error));
      },
    );
  };

  const field =
    "h-9 w-44 border border-primary/40 bg-background/80 px-3 font-mono text-sm text-foreground outline-none select-text placeholder:text-muted-foreground focus-visible:border-primary focus-visible:shadow-[0_0_12px_-2px_var(--primary)] disabled:opacity-60";

  return (
    <div className="relative h-full select-none bg-[#01060b]">
      <Backdrop />
      <header className="absolute inset-x-0 top-0 flex h-9 items-center justify-between px-3 font-mono text-xs tracking-[0.18em] uppercase">
        <span className="hud-glow font-semibold text-primary">Helox</span>
        <PowerMenu prefix="greeter" deeds={["reboot", "shutdown"]} />
      </header>
      <form onSubmit={submit} aria-label={t.login.title} className="hud-corners absolute bottom-16 left-1/2 flex -translate-x-1/2 items-end gap-3 border border-primary/30 bg-card/90 px-5 py-4">
        <label className="grid gap-1.5 font-mono text-[11px] tracking-[0.2em] text-muted-foreground uppercase">
          {t.login.user}
          <input className={field} value={user} onChange={(event) => setUser(event.target.value)} autoComplete="username" autoCapitalize="none" spellCheck={false} disabled={stage !== "asking"} />
        </label>
        <label className="grid gap-1.5 font-mono text-[11px] tracking-[0.2em] text-muted-foreground uppercase">
          {t.login.password}
          <input ref={passwordField} className={field} type="password" value={password} onChange={(event) => setPassword(event.target.value)} autoComplete="current-password" autoFocus disabled={stage !== "asking"} />
        </label>
        <button
          type="submit"
          disabled={stage !== "asking" || !user.trim()}
          className="h-9 border border-primary bg-primary/15 px-5 font-mono text-xs font-semibold tracking-[0.2em] text-foreground uppercase outline-none hover:bg-primary/30 focus-visible:bg-primary/30 disabled:opacity-60"
        >
          {stage === "checking" ? t.login.checking : stage === "entering" ? t.login.entering : t.login.enter}
        </button>
        <p role="alert" className="absolute inset-x-0 -bottom-8 text-center font-mono text-xs tracking-[0.1em] text-destructive">
          {failure}
        </p>
      </form>
    </div>
  );
}

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
createRoot(document.getElementById("root")!).render(<Login />);
