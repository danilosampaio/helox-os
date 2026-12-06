// end-to-end check of the bridge on the host: token, the figures of the machine, session requests.
// Run it with the bridge started as: webdesk-bridge --token dev --listen 127.0.0.1:7899 --control-fd 3 3> FILE
// and CONTROL=FILE in this script's environment. With LINES=1 it checks, against the same bridge, the two
// connections of lines the desktop's window program uses on Redox. With GREETER=1 it checks the sign-in mode instead, against
// a bridge started as: WEBDESK_GREETER_TRY=user:secret webdesk-bridge --greeter --token dev --listen 127.0.0.1:7899
// With ROOT=path/to/webdesk-bridge it starts the bridge itself and plays the session's root script to it.
const url = "ws://127.0.0.1:7899";
const open = () => new Promise((res, rej) => { const ws = new WebSocket(url); ws.onopen = () => res(ws); ws.onerror = rej; });
const rpc = (ws) => { let id = 0; const waiting = new Map();
  // what is not text is the bridge's beat, with nothing in it
  ws.onmessage = (m) => { if (typeof m.data !== "string") return; const b = JSON.parse(m.data); waiting.get(b.id)?.(b); };
  return { call: (method, params = {}) => new Promise((res) => { waiting.set(++id, res); ws.send(JSON.stringify({ id, method, params })); }) }; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const check = (name, ok, extra = "") => { console.log(ok ? "ok  " : "FAIL", name, extra); if (!ok) process.exitCode = 1; };

if (process.env.LINES) {
  // the way the desktop's window program reaches the bridge: two connections, one for each direction
  const net = await import("node:net");
  const connect = (way) => new Promise((res) => { const s = net.connect(7899, "127.0.0.1", () => { s.write(`webdesk-lines ${way} dev\n`); res(s); }); });
  const down = await connect("down"); await sleep(100); const up = await connect("up");
  const got = []; let rest = "";
  down.on("data", (d) => { const parts = (rest + d).split("\n"); rest = parts.pop(); for (const p of parts) got.push(JSON.parse(p)); });
  const ask = (id, method, params = {}) => up.write(JSON.stringify({ id, method, params }) + "\n");
  ask(1, "sys.info"); await sleep(300);
  check("an answer comes back on the other connection", got.find((m) => m.id === 1)?.result?.os === "linux");
  const bad = net.connect(7899, "127.0.0.1", () => bad.write("webdesk-lines up wrong\n")); let dropped = false; bad.on("close", () => (dropped = true));
  await sleep(400); check("a wrong token is dropped", dropped);
  up.end(); down.end(); await sleep(300);
  process.exit(process.exitCode ?? 0);
}

if (process.env.ROOT) {
  // what only root can do for a desktop: ROOT is the bridge's program, started here with this script in the
  // place of the session's root script, reading what the bridge asks and answering "ok" or "no"
  const { spawn } = await import("node:child_process");
  const bridge = spawn(process.env.ROOT, ["--token", "dev", "--listen", "127.0.0.1:7899", "--control-fd", "3", "--answers-fd", "4"], { stdio: ["ignore", "ignore", "inherit", "pipe", "pipe"] });
  const hex = (text) => "h" + Buffer.from(text).toString("hex");
  const asked = [];
  bridge.stdio[3].on("data", (data) => { for (const line of String(data).split("\n").filter(Boolean)) {
    asked.push(line);
    bridge.stdio[4].write([`check ${hex("sécret 1")}`, `password ${hex("")} ${hex("new one")}`, "set keymap br"].includes(line) ? "ok\n" : "no\n"); } });
  await sleep(400);
  const ws = await open(); const c = rpc(ws); await c.call("auth", { token: "dev" });
  check("the right password is told from", (await c.call("session.check", { password: "sécret 1" })).result === true);
  const before = Date.now();
  check("a wrong one", (await c.call("session.check", { password: "guess" })).result === false);
  check("which costs a moment", Date.now() - before >= 900);
  check("a password is changed, an empty old one included", (await c.call("session.password", { old: "", new: "new one" })).result === null);
  check("and not with the wrong old one", (await c.call("session.password", { old: "x", new: "y" })).error?.code === "denied");
  check("a setting is passed on", (await c.call("settings.set", { name: "keymap", value: "br" })).result === null && asked.includes("set keymap br"));
  check("a value root refuses is an error", (await c.call("settings.set", { name: "keymap", value: "xx" })).error?.code === "invalid");
  const sent = asked.length;
  check("a value with more than a word in it never leaves", (await c.call("settings.set", { name: "timezone", value: "UTC\nset keymap us" })).error?.code === "invalid" && (await c.call("settings.set", { name: "timezone", value: "a b" })).error?.code === "invalid" && asked.length === sent);
  check("nor a setting there is not", (await c.call("settings.set", { name: "passwd", value: "x" })).error?.code === "invalid" && asked.length === sent);
  check("settings are read", "keymaps" in ((await c.call("settings.get")).result ?? {}));
  ws.close(); bridge.kill();
  process.exit(process.exitCode ?? 0);
}

if (process.env.GREETER) {
  const ws = await open(); const c = rpc(ws);
  let ended = false; ws.onclose = () => (ended = true);
  await c.call("auth", { token: "dev" });
  check("the sign-in bridge does not start apps", (await c.call("app.start", { name: "files" })).error?.code === "unsupported");
  const before = Date.now();
  check("a wrong password is refused", (await c.call("greeter.login", { user: "user", password: "guess" })).error?.code === "denied");
  check("and costs a moment", Date.now() - before >= 900);
  check("the right one is accepted", (await c.call("greeter.login", { user: "user", password: "secret" })).result === null);
  await sleep(800); check("and the bridge ends once it is settled", ended);
  process.exit(process.exitCode ?? 0);
}

let ws = await open(); let c = rpc(ws);
let closed = false; ws.onclose = () => (closed = true);
check("refused before the token", (await c.call("sys.info")).error?.code === "unauthorized");
await sleep(200); check("connection ended after a wrong start", closed);

ws = await open(); c = rpc(ws);
check("token accepted", (await c.call("auth", { token: "dev" })).result === null);
check("sys.info", (await c.call("sys.info")).result?.os === "linux");
{ const stats = (await c.call("sys.stats")).result;
  check("sys.stats tells of the processor, the memory and what runs", stats?.cpu?.total > stats?.cpu?.busy && stats?.cpu?.cores >= 1 && stats?.memory?.total > stats?.memory?.used && stats?.storage?.total > stats?.storage?.used && (await c.call("sys.stats", { processes: false })).result?.processes?.length === 0 && stats?.processes?.length > 0 && stats.processes.every((p) => p.pid > 0 && p.name && p.memory > 0), JSON.stringify(stats?.cpu));
  check("net.status tells the machine's address, or that it has none", "address" in ((await c.call("net.status")).result ?? {})); }
ws.close();
// what the desktop asks about the session goes, in writing, to whoever started the bridge
ws = await open(); c = rpc(ws);
await c.call("auth", { token: "dev" });
await c.call("session.logout"); await sleep(200);
const { readFileSync } = await import("node:fs");
check("sign-out is passed on to whoever started the session", readFileSync(process.env.CONTROL ?? "/dev/null", "utf8") === "logout\n");
check("the session bridge does not check passwords", (await c.call("greeter.login", { user: "user", password: "secret" })).error?.code === "unsupported");
ws.close();
