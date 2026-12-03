import { useEffect, useState } from "react";

import { t } from "./messages";
import { bridge } from "./system";
import { notify } from "./notices";

export type Network = { address: string | null; router: string | null; names: string | null };

/** The machine's place on the network, asked again every ten seconds; a notice tells when it comes or goes. */
export function useNetwork(): Network | null {
  const [network, setNetwork] = useState<Network | null>(null);
  useEffect(() => {
    let last: boolean | null = null;
    const ask = () =>
      bridge.call<Network>("net.status").then(
        (now) => {
          setNetwork(now);
          const on = now.address !== null;
          if (last !== null && last !== on) notify(on ? t.network.back(now.address!) : t.network.lost);
          last = on;
        },
        () => undefined,
      );
    void ask();
    const timer = setInterval(ask, 10_000);
    return () => clearInterval(timer);
  }, []);
  return network;
}
