// What an app's page uses to ask the system for something. The request goes to the desktop, which decides
// whether this app may do it; nothing here reaches the system by itself.
//
// On Redox the page is in a window of its own and speaks to the desktop through the window program. In an
// ordinary browser, as when the shell is worked on, the desktop's page frames it and they speak by message.

import { shortcutOf } from "../shortcuts";

type Pending = { resolve: (value: unknown) => void; reject: (error: { code: string; message: string }) => void };
type Answer = { webdesk?: number; id?: number; result?: unknown; error?: { code: string; message: string } };

let nextId = 1;
const pending = new Map<number, Pending>();
const outside = (window as unknown as { webkit?: { messageHandlers?: { app?: { postMessage(text: string): void } } } }).webkit?.messageHandlers?.app;

function receive(body: Answer) {
  if (!body || body.webdesk !== 1) return;
  const waiting = body.id === undefined ? undefined : pending.get(body.id);
  if (!waiting) return;
  pending.delete(body.id!);
  if (body.error) waiting.reject(body.error);
  else waiting.resolve(body.result);
}

// Only the desktop is listened to: the window program calls this for it, or it is the page that frames this one.
(window as unknown as { __webdeskSay: (body: Answer) => void }).__webdeskSay = receive;
addEventListener("message", (message) => {
  if (!outside && message.source === parent) receive(message.data as Answer);
});

export function call<T = unknown>(method: string, params: object = {}): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve: resolve as (value: unknown) => void, reject });
    const body = { webdesk: 1, id, method, params };
    if (outside) outside.postMessage(JSON.stringify(body));
    // The shell is opened from a file and has no address to name: the message goes to the window that frames this page.
    else parent.postMessage(body, "*");
  });
}

// The desktop's own key combinations are its to answer, wherever the keyboard is: one pressed here is
// handed over, before this page or anything in it sees the key.
addEventListener(
  "keydown",
  (event) => {
    const shortcut = shortcutOf(event);
    if (!shortcut) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    void call("shell.key", { shortcut }).catch(() => undefined);
  },
  true,
);
