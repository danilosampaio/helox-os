import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { Lock, Wifi as WifiIcon } from "lucide-react";

import { Button } from "../../components/ui/button";
import { Select } from "../../components/ui/select";
import { errorText, language, t, timeZone } from "../../messages";
import { call } from "../client";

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

type WifiNetwork = { ssid: string; signal: number; channel: number; security: "open" | "wpa2" | "unsupported" };
type WifiStatus = { present: boolean; state?: "idle" | "scanning" | "connecting" | "connected" | "failed"; ssid?: string | null; signal?: number | null; reason?: string | null; networks?: WifiNetwork[] };

/** How strong a network is heard, as one to four bars: from the decibels the card measures. */
function Bars({ signal }: { signal: number }) {
  const bars = signal >= -55 ? 4 : signal >= -67 ? 3 : signal >= -78 ? 2 : 1;
  return (
    <span className="flex h-3.5 flex-none items-end gap-0.5" aria-label={t.settings.wifiSignal(bars)}>
      {[1, 2, 3, 4].map((bar) => (
        <span key={bar} className={bar <= bars ? "w-1 bg-primary" : "w-1 bg-muted"} style={{ height: `${bar * 25}%` }} />
      ))}
    </span>
  );
}

/** The wireless network: the networks the card hears, the one it is on, and joining one with its passphrase. */
function Wireless() {
  const [status, setStatus] = useState<WifiStatus | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [passphrase, setPassphrase] = useState("");
  const [note, setNote] = useState<{ text: string; bad?: boolean } | null>(null);
  const ask = () => void call<WifiStatus>("wifi.status").then(setStatus, () => undefined);
  useEffect(() => {
    ask();
    const timer = setInterval(ask, 3000);
    return () => clearInterval(timer);
  }, []);
  if (!status) return null;
  if (!status.present) return <p className="text-muted-foreground">{t.settings.wifiNone}</p>;

  const join = (network: WifiNetwork) =>
    call("wifi.connect", { ssid: network.ssid, passphrase: network.security === "open" ? "" : passphrase }).then(
      () => {
        setPicked(null);
        setPassphrase("");
        setNote(null);
        ask();
      },
      (failure) => setNote({ text: errorText(failure), bad: true }),
    );
  const state = status.state ?? "idle";
  const on = status.ssid ?? "";
  const said = state === "connected" ? t.settings.wifiOn(on) : state === "connecting" ? t.settings.wifiJoining(on) : state === "failed" ? t.settings.wifiFailed(on, status.reason ?? "") : state === "scanning" ? t.settings.wifiScanning : t.settings.wifiOff;
  return (
    <div className="grid gap-2">
      <div className="flex items-center gap-2">
        <WifiIcon className="size-4 flex-none text-primary" aria-hidden />
        <p role="status" className={state === "failed" ? "min-w-0 flex-1 text-destructive" : "min-w-0 flex-1"}>
          {said}
        </p>
        {(state === "connected" || state === "connecting" || state === "failed") && (
          <Button size="sm" variant="outline" className="flex-none" onClick={() => void call("wifi.forget").then(ask, () => undefined)}>
            {t.settings.wifiForget}
          </Button>
        )}
        <Button size="sm" variant="outline" className="flex-none" onClick={() => void call("wifi.scan").then(ask, () => undefined)}>
          {t.settings.wifiScan}
        </Button>
      </div>
      <ul className="grid max-h-56 gap-px overflow-y-auto rounded-md border">
        {(status.networks ?? []).map((network) => {
          const open = picked === network.ssid;
          const usable = network.security !== "unsupported";
          return (
            <li key={network.ssid} className="grid gap-2 px-2 py-1.5">
              <button
                type="button"
                className="flex items-center gap-2 text-left outline-none focus-visible:text-primary disabled:opacity-50"
                disabled={!usable}
                aria-expanded={open}
                onClick={() => {
                  setPicked(open ? null : network.ssid);
                  setPassphrase("");
                  setNote(null);
                }}
              >
                <Bars signal={network.signal} />
                <span className="min-w-0 flex-1 truncate">{network.ssid}</span>
                {network.security !== "open" && <Lock className="size-3.5 flex-none text-muted-foreground" aria-hidden />}
                {!usable && <span className="flex-none text-xs text-muted-foreground">{t.settings.wifiUnsupported}</span>}
                {state === "connected" && network.ssid === on && <span className="flex-none text-xs text-primary">{t.settings.wifiThis}</span>}
              </button>
              {open && (
                <form
                  className="flex items-center gap-2"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void join(network);
                  }}
                >
                  {network.security !== "open" && <input type="password" autoFocus aria-label={t.settings.wifiPassphrase} placeholder={t.settings.wifiPassphrase} className={field} value={passphrase} onChange={(event) => setPassphrase(event.target.value)} />}
                  <Button size="sm" type="submit" className="flex-none" disabled={network.security !== "open" && (passphrase.length < 8 || passphrase.length > 63)}>
                    {t.settings.wifiJoin}
                  </Button>
                </form>
              )}
            </li>
          );
        })}
        {(status.networks ?? []).length === 0 && <li className="px-2 py-1.5 text-muted-foreground">{t.settings.wifiNothing}</li>}
      </ul>
      {note && (
        <p role="alert" className="text-xs text-destructive">
          {note.text}
        </p>
      )}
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
        <Wireless />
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
    </div>
  );
}

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
createRoot(document.getElementById("root")!).render(<SettingsApp />);
