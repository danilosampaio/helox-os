import { Bridge } from "./bridge";
import { Broker } from "./broker";

// The session starts the desktop with the bridge's address and token after the "#": index.html#bridge=ws://…&token=…
// They are read once and taken out of the address, so that nothing shown or copied later carries the token.
const given = new URLSearchParams(location.hash.slice(1));
history.replaceState(null, "", location.pathname + location.search);

export const bridge = new Bridge(given.get("bridge") ?? (given.has("token") ? "ws://127.0.0.1:7878" : null), given.get("token"));
export const broker = new Broker(bridge);
