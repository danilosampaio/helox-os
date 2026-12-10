import { Lock, Wifi as WifiIcon } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "./components/ui/button";
import { errorText, t } from "./messages";

type Call = <T = unknown>(method: string, params?: Record<string, unknown>) => Promise<T>;
const field = "h-8 min-w-0 flex-1 rounded-md border bg-background px-2 outline-none focus-visible:border-ring";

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

/**
 * The wireless network: the networks the card hears, the one it is on, and joining one with its passphrase.
 * In Settings and in the panel of the network sign of the top strip: `call` is how each of the two asks
 * the system.
 */
export function Wireless({ call, strip }: { call: Call; strip?: boolean }) {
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
            {/* The same deed under the word asked for in the strip: there it is the way to leave a network. */}
            {strip ? t.settings.wifiLeave : t.settings.wifiForget}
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
