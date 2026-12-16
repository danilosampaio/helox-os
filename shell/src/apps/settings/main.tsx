import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { createRoot } from "react-dom/client";

import { Button } from "../../components/ui/button";
import { Select } from "../../components/ui/select";
import { errorText, language, t, timeZone } from "../../messages";
import { call } from "../client";
import { Wireless } from "../../Wireless";

type Settings = { keymap: string | null; timezone: string | null; language: string | null; keymaps: string[] };
type Name = "keymap" | "timezone" | "language";

/** The layouts Redox's input program has, by the name people know them by. One not listed shows as it is. */
const LAYOUTS: Record<string, string> = {
  br: "Português (Brasil, ABNT2)",
  us: "English (US)",
  gb: "English (UK)",
  dvorak: "English (Dvorak)",
  azerty: "Français (AZERTY)",
  bepo: "Français (BÉPO)",
  it: "Italiano",
};
const LANGUAGES: Record<string, string> = { pt: "Português (Brasil)", en: "English" };
/** The zones to pick from: all the engine knows, or a few when it cannot tell. */
const ZONES: string[] = (Intl as { supportedValuesOf?: (key: string) => string[] }).supportedValuesOf?.("timeZone") ?? [
  "America/Fortaleza",
  "America/Sao_Paulo",
  "America/Manaus",
  "America/New_York",
  "America/Los_Angeles",
  "Europe/Lisbon",
  "Europe/London",
  "Europe/Berlin",
  "Asia/Tokyo",
  "UTC",
];

const field = "h-8 min-w-0 flex-1 rounded-md border bg-background px-2 outline-none focus-visible:border-ring";

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="grid gap-2.5 border-b p-4 last:border-b-0">
      <h2 className="font-mono text-xs font-semibold tracking-[0.2em] text-primary uppercase">{title}</h2>
      {children}
    </section>
  );
}

/** One setting of the machine: a list to pick from, and a button that asks for the pick to be kept. */
function Choice({ name, label, value, options, onSaved }: { name: Name; label: string; value: string; options: [string, string][]; onSaved: (value: string) => void }) {
  const [picked, setPicked] = useState(value);
  const [note, setNote] = useState<{ text: string; bad?: boolean } | null>(null);
  useEffect(() => setPicked(value), [value]);
  const apply = () =>
    call("settings.set", { name, value: picked }).then(
      () => {
        onSaved(picked);
        setNote({ text: t.settings.applied });
      },
      (failure) => setNote({ text: errorText(failure), bad: true }),
    );
  return (
    <div className="grid gap-1">
      <div className="flex items-center gap-2">
        <span className="w-40 flex-none text-muted-foreground">{label}</span>
        <Select
          label={label}
          value={picked}
          options={options}
          onChange={(key) => {
            setPicked(key);
            setNote(null);
          }}
        />
        <Button size="sm" className="flex-none" disabled={picked === value} onClick={() => void apply()}>
          {t.settings.apply}
        </Button>
      </div>
      {note && (
        <p role={note.bad ? "alert" : "status"} className={note.bad ? "pl-42 text-xs text-destructive" : "pl-42 text-xs text-primary"}>
          {note.text}
        </p>
      )}
    </div>
  );
}

function Password() {
  const [current, setCurrent] = useState("");
  const [fresh, setFresh] = useState("");
  const [again, setAgain] = useState("");
  const [note, setNote] = useState<{ text: string; bad?: boolean } | null>(null);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (fresh !== again) return setNote({ text: t.settings.differ, bad: true });
    call("session.password", { old: current, new: fresh }).then(
      () => {
        setCurrent("");
        setFresh("");
        setAgain("");
        setNote({ text: t.settings.changed });
      },
      (failure: { code?: string }) => setNote({ text: failure?.code === "denied" ? t.settings.wrongCurrent : errorText(failure), bad: true }),
    );
  };
  const row = (label: string, value: string, set: (value: string) => void, autoComplete: string) => (
    <label className="flex items-center gap-2">
      <span className="w-40 flex-none text-muted-foreground">{label}</span>
      <input type="password" autoComplete={autoComplete} className={field} value={value} onChange={(event) => (set(event.target.value), setNote(null))} />
    </label>
  );
  return (
    <form className="grid gap-2" onSubmit={submit}>
      {row(t.settings.current, current, setCurrent, "current-password")}
      {row(t.settings.fresh, fresh, setFresh, "new-password")}
      {row(t.settings.again, again, setAgain, "new-password")}
      <div className="flex items-center gap-2 pl-42">
        <Button size="sm" type="submit">
          {t.settings.change}
        </Button>
        {note && (
          <p role={note.bad ? "alert" : "status"} className={note.bad ? "text-xs text-destructive" : "text-xs text-primary"}>
            {note.text}
          </p>
        )}
      </div>
      <p className="pl-42 text-xs text-muted-foreground">{t.settings.noPassword}</p>
    </form>
  );
}

type Check = { live?: boolean; current?: string; available?: string; built?: string; packages?: string[]; added?: string[]; error?: string };
type Progress = { started: boolean; lines: string[]; ended: boolean | null; loader: boolean };

/** Helox's own updates (helox-update): whether a newer release is out, and installing it, as root. */
function Updates() {
  const [check, setCheck] = useState<Check | null>(null);
  const [busy, setBusy] = useState<"checking" | "updating" | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [error, setError] = useState<string | null>(null);

  const look = () => {
    setBusy("checking");
    setError(null);
    call<Check>("update.check").then(
      (found) => (setCheck(found), setBusy(null), found.error && setError(found.error)),
      (failure) => (setError(errorText(failure)), setBusy(null)),
    );
  };
  const start = () => {
    setError(null);
    call("update.start").then(
      () => setBusy("updating"),
      (failure) => setError(errorText(failure)),
    );
  };
  // While it runs, what it says is read again every second.
  useEffect(() => {
    if (busy !== "updating") return;
    const timer = setInterval(
      () =>
        void call<Progress>("update.status").then((told) => {
          setProgress(told);
          if (told.ended !== null) setBusy(null);
        }),
      1000,
    );
    return () => clearInterval(timer);
  }, [busy]);

  const names = [...(check?.packages ?? []), ...(check?.added ?? [])];
  const count = names.length;
  const ended = progress?.ended;
  return (
    <div className="grid gap-2">
      {check?.live && <p className="text-muted-foreground">{t.settings.updateLive}</p>}
      {check && !check.live && !check.error && (
        <p>{count === 0 ? t.settings.updateNone(check.current ?? "?") : t.settings.updateFound(check.available ?? "?", count)}</p>
      )}
      {check && !check.live && count > 0 && ended == null && (
        <p className="text-xs text-muted-foreground">
          {t.settings.updateCurrent(check.current ?? "?")} {names.slice(0, 12).join(", ")}
          {count > 12 ? ", …" : ""}
        </p>
      )}
      {progress && progress.lines.length > 0 && (
        <pre className="max-h-40 overflow-auto rounded-md border bg-muted/40 p-2 font-mono text-xs whitespace-pre-wrap">{progress.lines.join("\n")}</pre>
      )}
      {ended === true && <p className="text-primary">{t.settings.updateDone}</p>}
      {ended === true && progress?.loader && <p className="text-xs text-muted-foreground">{t.settings.updateLoader}</p>}
      {ended === false && <p className="text-destructive">{t.settings.updateFailed}</p>}
      {error && (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
      <div className="flex items-center gap-2">
        {ended === true ? (
          <Button size="sm" onClick={() => void call("session.reboot").catch((failure) => setError(errorText(failure)))}>
            {t.settings.updateRestart}
          </Button>
        ) : (
          <>
            <Button size="sm" variant={count > 0 ? "outline" : "default"} disabled={busy !== null} onClick={look}>
              {busy === "checking" ? t.settings.updateChecking : t.settings.updateCheck}
            </Button>
            {check && !check.live && count > 0 && (
              <Button size="sm" disabled={busy !== null} onClick={start}>
                {busy === "updating" ? t.settings.updateRunning : t.settings.updateApply}
              </Button>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function SettingsApp() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => void call<Settings>("settings.get").then(setSettings, (failure) => setError(errorText(failure))), []);
  const saved = (name: Name) => (value: string) => setSettings((now) => now && { ...now, [name]: value });

  // What is set now is always in the list, even when the list does not know it.
  const withCurrent = (keys: string[], current: string) => (keys.includes(current) ? keys : [current, ...keys]);
  const keymap = settings?.keymap ?? "us";
  const zone = settings?.timezone ?? timeZone ?? "UTC";
  const spoken = settings?.language ?? language;

  return (
    <div className="h-full overflow-x-hidden overflow-y-auto bg-background text-sm text-foreground">
      {error && (
        <p role="alert" className="border-b bg-destructive/10 px-4 py-2 text-destructive">
          {error}
        </p>
      )}
      <Section title={t.settings.wifi}>
        <Wireless call={call} />
      </Section>
      <Section title={t.settings.keyboard}>
        <Choice name="keymap" label={t.settings.layout} value={keymap} options={withCurrent(settings?.keymaps ?? [], keymap).map((key) => [key, LAYOUTS[key] ?? key])} onSaved={saved("keymap")} />
      </Section>
      <Section title={t.settings.region}>
        <Choice name="language" label={t.settings.language} value={spoken} options={Object.entries(LANGUAGES)} onSaved={saved("language")} />
        <Choice name="timezone" label={t.settings.zone} value={zone} options={withCurrent(ZONES, zone).map((key) => [key, key.replaceAll("_", " ")])} onSaved={saved("timezone")} />
        <p className="text-xs text-muted-foreground">{t.settings.nextSignIn}</p>
      </Section>
      <Section title={t.settings.password}>
        <Password />
      </Section>
      <Section title={t.settings.updates}>
        <Updates />
      </Section>
    </div>
  );
}

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
createRoot(document.getElementById("root")!).render(<SettingsApp />);
