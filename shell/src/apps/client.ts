// What an app's page uses to ask the system for something. The request goes to the shell, which frames the
// page and decides whether this app may do it; nothing here reaches the system by itself.

import { shortcutOf } from "../shortcuts";

type Pending = { resolve: (value: unknown) => void; reject: (error: { code: string; message: string }) => void };
export type SystemEvent = { event: string; pty?: number; code?: number | null; data?: ArrayBuffer };

let nextId = 1;
const pending = new Map<number, Pending>();
const listeners = new Set<(event: SystemEvent) => void>();

addEventListener("message", (message) => {
  // Only the shell is listened to.
  if (message.source !== parent) return;
  const body = message.data as { webdesk?: number; id?: number; result?: unknown; error?: { code: string; message: string } } & Partial<SystemEvent>;
  if (!body || body.webdesk !== 1) return;
  if (body.event) {
    for (const listener of listeners) listener(body as SystemEvent);
    return;
  }
  const waiting = body.id === undefined ? undefined : pending.get(body.id);
  if (!waiting) return;
  pending.delete(body.id!);
  if (body.error) waiting.reject(body.error);
  else waiting.resolve(body.result);
});

export function call<T = unknown>(method: string, params: object = {}): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve: resolve as (value: unknown) => void, reject });
    // The shell is opened from a file and has no address to name: the message goes to the window that frames this page.
    parent.postMessage({ webdesk: 1, id, method, params }, "*");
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

export function onSystemEvent(listener: (event: SystemEvent) => void) {
  listeners.add(listener);
}
