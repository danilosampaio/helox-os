// end-to-end check of the bridge on the host: token, files, a terminal that speaks first, hang-up, session requests.
// Run it with the bridge started as: webdesk-bridge --token dev --listen 127.0.0.1:7899 --control-fd 3 3> FILE
// and CONTROL=FILE in this script's environment. With GREETER=1 it checks the sign-in mode instead, against
// a bridge started as: WEBDESK_GREETER_TRY=user:secret webdesk-bridge --greeter --token dev --listen 127.0.0.1:7899
const url = "ws://127.0.0.1:7899";
const open = () => new Promise((res, rej) => { const ws = new WebSocket(url); ws.binaryType = "arraybuffer"; ws.onopen = () => res(ws); ws.onerror = rej; });
const rpc = (ws) => { let id = 0; const waiting = new Map(); const out = []; const events = [];
  ws.onmessage = (m) => { if (typeof m.data !== "string") { out.push(Buffer.from(m.data).subarray(4).toString()); return; }
    const b = JSON.parse(m.data); if (b.event) return events.push(b); waiting.get(b.id)?.(b); };
  return { out, events, call: (method, params = {}) => new Promise((res) => { waiting.set(++id, res); ws.send(JSON.stringify({ id, method, params })); }) }; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const check = (name, ok, extra = "") => { console.log(ok ? "ok  " : "FAIL", name, extra); if (!ok) process.exitCode = 1; };

if (process.env.GREETER) {
  const ws = await open(); const c = rpc(ws);
  let ended = false; ws.onclose = () => (ended = true);
  await c.call("auth", { token: "dev" });
  check("the sign-in bridge reaches no files", (await c.call("fs.list", { path: "/" })).error?.code === "unsupported");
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
check("fs.list", Array.isArray((await c.call("fs.list", { path: "/tmp" })).result?.entries ?? (await c.call("fs.list", { path: "/tmp" })).result));
const { pty } = (await c.call("pty.open", { cols: 80, rows: 24 })).result;
await sleep(1500);
check("the terminal's prompt arrives with nothing sent", c.out.join("").length > 0, JSON.stringify(c.out.join("").slice(-30)));
await c.call("pty.write", { pty, data: "echo ponte-$((6*7))\n" }); await sleep(800);
check("command output", c.out.join("").includes("ponte-42"));
const big = await c.call("pty.write", { pty, data: "seq 1 20000 | tail -1\n" }); await sleep(1500);
check("large output passes", c.out.join("").includes("20000"));
check("the shell has job control", !/no job control/.test(c.out.join("")));
await c.call("pty.write", { pty, data: "sleep 30\n" }); await sleep(500);
await c.call("pty.write", { pty, data: "\x03" }); await sleep(500);
await c.call("pty.write", { pty, data: "echo after-$?\n" }); await sleep(600);
check("Ctrl+C ends what runs in the terminal", c.out.join("").includes("after-130"), JSON.stringify(c.out.join("").slice(-40)));
await c.call("pty.write", { pty, data: "exit\n" }); await sleep(800);
check("exit event", c.events.some((e) => e.event === "pty.exit" && e.pty === pty));
const second = (await c.call("pty.open", { cols: 80, rows: 24 })).result.pty; await sleep(500);
await c.call("pty.write", { pty: second, data: "echo $$ > /tmp/webdesk-bridge-test.pid\n" }); await sleep(500);
ws.close(); await sleep(1000);
// what the desktop asks about the session goes, in writing, to whoever started the bridge
ws = await open(); c = rpc(ws);
await c.call("auth", { token: "dev" });
await c.call("session.logout"); await sleep(200);
const { readFileSync, existsSync } = await import("node:fs");
check("sign-out is passed on to whoever started the session", readFileSync(process.env.CONTROL ?? "/dev/null", "utf8") === "logout\n");
check("the session bridge does not check passwords", (await c.call("greeter.login", { user: "user", password: "secret" })).error?.code === "unsupported");
ws.close();

const pid = readFileSync("/tmp/webdesk-bridge-test.pid", "utf8").trim();
check("shell ended when the desktop went away", !existsSync(`/proc/${pid}`), pid);
