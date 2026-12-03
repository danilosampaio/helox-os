import "@xterm/xterm/css/xterm.css";

import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";

import { errorText, t } from "../../messages";
import { call, onSystemEvent } from "../client";

const screen = document.getElementById("terminal")!;
const terminal = new Terminal({
  fontFamily: '"Intel One Mono", "DejaVu Sans Mono", monospace',
  fontSize: 14,
  cursorBlink: true,
  theme: { background: "#030b12", foreground: "#c9f6ff", cursor: "#22e3ff", cursorAccent: "#030b12", selectionBackground: "rgba(34, 227, 255, 0.3)" },
});
const fit = new FitAddon();
terminal.loadAddon(fit);
// Ctrl+C and Ctrl+V belong to the programs in the terminal: copying and pasting take Shift as well, as in
// other terminals. The engine does the work, on the terminal's selection and its hidden text field.
terminal.attachCustomKeyEventHandler((event) => {
  if (event.type !== "keydown" || !event.ctrlKey || !event.shiftKey || event.altKey) return true;
  const deed = { c: "copy", v: "paste" }[event.key.toLowerCase()];
  if (!deed) return true;
  event.preventDefault();
  document.execCommand(deed);
  return false;
});
terminal.open(screen);
fit.fit();

async function start() {
  // A shell on the system, at the size this window has now.
  const { pty } = await call<{ pty: number }>("pty.open", { cols: terminal.cols, rows: terminal.rows });
  onSystemEvent((event) => {
    if (event.pty !== pty) return;
    if (event.event === "pty.data" && event.data) terminal.write(new Uint8Array(event.data));
    if (event.event === "pty.exit") terminal.write(`\r\n\x1b[2m${t.terminal.ended}\x1b[0m`);
  });
  terminal.onData((data) => void call("pty.write", { pty, data }).catch(() => undefined));
  terminal.onResize(({ cols, rows }) => void call("pty.resize", { pty, cols, rows }).catch(() => undefined));
  new ResizeObserver(() => fit.fit()).observe(screen);
  terminal.focus();
  // The engine does not let a page in a frame take the keyboard by itself before the person has used that
  // page. Opened from the desktop, its first keys therefore arrive with nothing focused: the terminal takes
  // the keyboard then, and until that has taken hold each key is handed to it here, once.
  addEventListener(
    "keydown",
    (event) => {
      if (!event.isTrusted || !terminal.textarea || document.activeElement === terminal.textarea) return;
      terminal.focus();
      event.preventDefault();
      terminal.textarea.dispatchEvent(new KeyboardEvent("keydown", event));
    },
    true,
  );
}

start().catch((error) => terminal.write(errorText(error)));
