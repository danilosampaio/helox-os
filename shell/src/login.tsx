import { cn } from "cn";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { createRoot } from "react-dom/client";

import { Backdrop } from "./Backdrop";
import { CaptureButtons } from "./CaptureButtons";
import { CaptureNote } from "./CaptureNote";
import { errorText, language, t } from "./messages";
import { PowerMenu } from "./PowerMenu";
import { program } from "./program";
import { bridge } from "./system";
import { wallReady } from "./wall";

type Stage = "user" | "password" | "checking" | "entering";
const LAST_USER = "webdesk-last-user";

const FIELD =
  "w-64 border-0 border-b border-primary/50 bg-transparent px-1 pb-1.5 text-center font-mono text-lg tracking-[0.12em] text-foreground caret-primary outline-none select-text placeholder:text-muted-foreground/60 focus-visible:border-primary disabled:opacity-60";

/**
 * The sign-in screen: the desktop's own backdrop, in the same place as the desktop has it, and floating on
 * it one field at a time: the name, then, once that is given, the password. The page only asks; the bridge
 * beside it, started for this screen alone, is what checks, and the session starts once it says yes. Then
 * the fields and the way out fade, which leaves the picture as the desktop will find it: the desktop's
 * strip, dock and instruments come up on it the same way.
 */
function Login() {
  const [user, setUser] = useState(() => localStorage.getItem(LAST_USER) ?? "user");
  const [password, setPassword] = useState("");
  const [stage, setStage] = useState<Stage>("user");
  const [failure, setFailure] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);

  // The field of the step at hand has the keyboard, also after a check that said no.
  useEffect(() => {
    if (stage === "user" || stage === "password") field.current?.focus();
  }, [stage]);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (stage === "user") {
      if (user.trim()) setStage("password");
      return;
    }
    if (stage !== "password") return;
    setStage("checking");
    setFailure(null);
    bridge.call("greeter.login", { user: user.trim(), password }).then(
      () => {
        localStorage.setItem(LAST_USER, user.trim());
        // Nothing more to do here: this screen is taken away and the desktop put in its place.
        setStage("entering");
      },
      (error: { code?: string }) => {
        setStage("password");
        setPassword("");
        setFailure(error?.code === "denied" ? t.login.wrong : errorText(error));
      },
    );
  };
  const back = () => {
    setPassword("");
    setFailure(null);
    setStage("user");
  };

  const leaving = stage === "entering";
  return (
    <div
      className="hud-wall relative flex h-full flex-col select-none"
      // A press beside the field does not take the keyboard from it.
      onMouseDown={(event) => {
        if (!(event.target as HTMLElement).closest("input, textarea, button, [role=menu]")) event.preventDefault();
      }}
    >
      <header className="hud-arrive relative z-10 flex h-7 flex-none items-center justify-between border-b border-primary/15 px-3 font-mono text-xs tracking-[0.18em] uppercase" style={{ animationDelay: "0.3s" }}>
        <span className="hud-glow flex h-6 items-center gap-2 font-semibold text-primary">
          <svg aria-hidden viewBox="0 0 16 16" className="size-4" fill="none" stroke="currentColor" strokeWidth="1.5">
            <path d="M8 1.2 14 4.6v6.8L8 14.8 2 11.4V4.6Z" />
            <circle cx="8" cy="8" r="2" fill="currentColor" stroke="none" />
          </svg>
          Helox
        </span>
        <span className={cn("flex items-center gap-3 transition-opacity duration-500", leaving && "opacity-0")}>
          {/* The screen can be captured here as on the desktop (nobody is signed in: the picture goes to
              the record of the session, where one is kept), and the same panel asks what happened. */}
          <CaptureButtons onCapture={(what) => program.capture(what)} />
          <PowerMenu prefix="greeter" deeds={["reboot", "shutdown"]} />
        </span>
      </header>
      <main className="relative min-h-0 flex-1 overflow-hidden">
        <div className="hud-arrive absolute inset-0" style={{ animationDelay: "0.7s" }}>
          <Backdrop />
        </div>
        <form
          onSubmit={submit}
          aria-label={t.login.title}
          className={cn("hud-arrive absolute top-[54%] left-1/2 grid -translate-x-1/2 justify-items-center gap-2 transition-opacity duration-500", leaving && "opacity-0")}
          style={{ animationDelay: "1.2s" }}
          onKeyDown={(event) => {
            if (event.key === "Escape" && stage === "password") back();
          }}
        >
          {stage === "user" ? (
            <label key="user" className="grid animate-in justify-items-center gap-2 font-mono text-[10px] tracking-[0.3em] text-muted-foreground uppercase duration-300 fade-in">
              {t.login.user}
              <input ref={field} className={FIELD} value={user} onChange={(event) => setUser(event.target.value)} onFocus={(event) => event.target.select()} autoComplete="username" autoCapitalize="none" spellCheck={false} />
            </label>
          ) : (
            <label key="password" className="grid animate-in justify-items-center gap-2 font-mono text-[10px] tracking-[0.3em] text-muted-foreground uppercase duration-300 fade-in">
              <button type="button" title={t.login.back} onClick={back} disabled={stage !== "password"} className="tracking-[0.3em] text-primary uppercase outline-none hover:text-foreground focus-visible:text-foreground">
                {user.trim()}
              </button>
              <input ref={field} className={FIELD} type="password" value={password} placeholder={t.login.password} onChange={(event) => setPassword(event.target.value)} autoComplete="current-password" disabled={stage !== "password"} />
            </label>
          )}
          <p role="alert" className="h-4 font-mono text-xs tracking-[0.1em] text-destructive">
            {failure}
          </p>
          <p className="font-mono text-[10px] tracking-[0.2em] text-muted-foreground/70 uppercase">{stage === "checking" ? t.login.checking : stage === "entering" ? t.login.entering : t.login.next}</p>
          {/* Enter in a field is what goes on; this is only what a form needs for that. */}
          <button type="submit" className="sr-only" tabIndex={-1}>
            {t.login.enter}
          </button>
        </form>
      </main>
      <div className="h-27 flex-none" />
      <CaptureNote />
    </div>
  );
}

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
void wallReady().then(() => createRoot(document.getElementById("root")!).render(<Login />));
