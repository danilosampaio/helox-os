import { useEffect, useState } from "react";

import { t } from "./messages";
import { EVERY } from "./meters";
import { bridge } from "./system";
import { notify } from "./notices";

/**
 * The machine's place on the network, and how busy the network is: bytes a second coming in and going
 * out since it was last asked (nothing where the system does not count them), and how the first went
 * over the last two minutes.
 */
export type Network = { address: string | null; router: string | null; names: string | null; wireless: boolean; down: number | null; up: number | null; past: number[] };
type Told = { address: string | null; router: string | null; names: string | null; wireless?: boolean; received?: number | null; sent?: number | null };

const REMEMBERED = 60;

/** Asked every two seconds, as the machine's other figures are; a notice tells when the network comes or goes. */
export function useNetwork(): Network | null {
  const [network, setNetwork] = useState<Network | null>(null);
  useEffect(() => {
    let last: boolean | null = null;
    let before: { received: number; sent: number; at: number } | null = null;
    let past: number[] = [];
    const ask = () =>
      bridge.call<Told>("net.status").then(
        (now) => {
          const at = performance.now();
          let down: number | null = null;
          let up: number | null = null;
          if (typeof now.received === "number" && typeof now.sent === "number") {
            if (before && at > before.at) {
              const seconds = (at - before.at) / 1000;
              down = Math.max(0, now.received - before.received) / seconds;
              up = Math.max(0, now.sent - before.sent) / seconds;
              past = [...past, down].slice(-REMEMBERED);
            }
            before = { received: now.received, sent: now.sent, at };
          }
          setNetwork({ address: now.address, router: now.router, names: now.names, wireless: now.wireless === true, down, up, past });
          const on = now.address !== null;
          if (last !== null && last !== on) notify(on ? t.network.back(now.address!) : t.network.lost);
          last = on;
        },
        () => undefined,
      );
    void ask();
    const timer = setInterval(ask, EVERY);
    return () => clearInterval(timer);
  }, []);
  return network;
}
