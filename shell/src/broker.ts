import { APPS, type App, type Permission } from "./apps";
import { Bridge, type BridgeError } from "./bridge";
import type { Shortcut } from "./shortcuts";
import { notify } from "./notices";

/** What each kind of request asks the app to be allowed; a method not listed here is refused to every app. */
const REQUIRED: Record<string, Permission | "any"> = {
  "sys.info": "any",
  "fs.list": "files",
  "fs.read": "files",
  "fs.write": "files",
  "fs.mkdir": "files",
  "fs.rename": "files",
  "fs.copy": "files",
  "fs.remove": "files",
  "pty.open": "terminal",
  "pty.write": "terminal",
  "pty.resize": "terminal",
  "pty.close": "terminal",
  // Answered by the desktop itself, not by the system.
  "app.open": "files",
  "window.title": "any",
  "shell.key": "any",
  "shell.notify": "any",
  "sys.stats": "system",
  "install.disks": "install",
  "install.start": "install",
  "install.status": "install",
  "fs.bytes": "files",
  "settings.get": "settings",
  "wifi.status": "settings",
  "wifi.scan": "settings",
  "wifi.connect": "settings",
  "wifi.forget": "settings",
  "settings.set": "settings",
  "session.password": "settings",
};

type AppMessage = { webdesk?: number; id?: number; method?: string; params?: { pty?: number } & Record<string, unknown> };

const DENIED: BridgeError = { code: "denied", message: "this app is not allowed to do that" };

/**
 * Stands between the apps and the system. An app's page asks by message; the shell knows which app it is by
 * the window the message came from, checks what that app is allowed, and only then passes the request on.
 */
export class Broker {
  /** The page that opened each terminal: only it may write to it, and its output goes only there. */
  private terminals = new Map<number, Window>();
  /** An app asks for a file to be opened with another app. */
  onOpen: (app: string, path: string | undefined) => void = () => undefined;
  /** A page says what its window holds, to be shown in the window's title. */
  onTitle: (page: Window, title: string) => void = () => undefined;
  /** One of the desktop's key combinations was pressed while an app's page had the keyboard. */
  onShortcut: (shortcut: Shortcut) => void = () => undefined;

  constructor(private readonly bridge: Bridge) {
    addEventListener("message", (event) => void this.onMessage(event));
    bridge.onOutput = (pty, data) => this.terminals.get(pty)?.postMessage({ webdesk: 1, event: "pty.data", pty, data }, "*", [data]);
    bridge.onEvent = (event) => {
      if (event.event !== "pty.exit" || event.pty === undefined) return;
      this.terminals.get(event.pty)?.postMessage({ webdesk: 1, ...event }, "*");
      this.terminals.delete(event.pty);
    };
  }

  /** A window was closed: the terminals its page had opened are hung up. */
  release(page: Window) {
    for (const [pty, owner] of this.terminals) {
      if (owner !== page) continue;
      this.terminals.delete(pty);
      void this.bridge.call("pty.close", { pty }).catch(() => undefined);
    }
  }

  private async onMessage(event: MessageEvent<AppMessage>) {
    const message = event.data;
    if (!message || message.webdesk !== 1 || typeof message.method !== "string" || typeof message.id !== "number") return;
    const page = event.source as Window | null;
    const app = page && appOf(page);
    if (!page || !app) return;
    // The pages are opened from files, which have no address of their own to name here: who receives is this very window.
    const reply = (body: { result: unknown } | { error: BridgeError }) => page.postMessage({ webdesk: 1, id: message.id, ...body }, "*");

    const required = REQUIRED[message.method];
    const allowed = required === "any" || (required !== undefined && app.permissions.includes(required));
    const params = message.params ?? {};
    const ownsTerminal = !message.method.startsWith("pty.") || message.method === "pty.open" || this.terminals.get(params.pty ?? -1) === page;
    if (!allowed || !ownsTerminal) return reply({ error: DENIED });

    if (message.method === "app.open") {
      this.onOpen(String(params.app), typeof params.path === "string" ? params.path : undefined);
      return reply({ result: null });
    }
    if (message.method === "shell.key") {
      this.onShortcut(String(params.shortcut) as Shortcut);
      return reply({ result: null });
    }
    if (message.method === "shell.notify") {
      // Said to come from the app, so that no page can pass for the desktop.
      notify(`${app.title}: ${String(params.text ?? "")}`);
      return reply({ result: null });
    }
    if (message.method === "window.title") {
      this.onTitle(page, String(params.title ?? "").slice(0, 80));
      return reply({ result: null });
    }

    try {
      const result = await this.bridge.call<{ pty?: number } | null>(message.method, params);
      if (message.method === "pty.open" && result?.pty !== undefined) this.terminals.set(result.pty, page);
      reply({ result });
    } catch (error) {
      reply({ error: error as BridgeError });
    }
  }
}

/** The app whose page this is, told by the window that frames it. */
function appOf(page: Window): App | undefined {
  for (const frame of document.querySelectorAll<HTMLIFrameElement>("[data-window] iframe")) {
    if (frame.contentWindow === page) return APPS.find((app) => app.id === frame.closest<HTMLElement>("[data-window]")?.dataset.app);
  }
  return undefined;
}
