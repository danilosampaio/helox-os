import { APPS, type App, type Permission } from "./apps";
import { Bridge, type BridgeError } from "./bridge";
import type { Shortcut } from "./shortcuts";
import { notify } from "./notices";

/** What each kind of request asks the app to be allowed; a method not listed here is refused to every app. */
const REQUIRED: Record<string, Permission | Permission[] | "any"> = {
  "sys.info": "any",
  // Answered by the desktop itself, not by the system.
  "window.title": "any",
  "shell.key": "any",
  "shell.notify": "any",
  "sys.stats": "system",
  "install.disks": "install",
  "install.start": "install",
  "install.look": "install",
  "install.resize": "install",
  "install.delete": "install",
  "install.repair": "install",
  "install.status": "install",
  // What comes after an installation (the machine starts again, from the disk) or an update.
  "session.reboot": ["install", "settings"],
  "settings.get": "settings",
  "wifi.status": "settings",
  "wifi.scan": "settings",
  "wifi.connect": "settings",
  "wifi.forget": "settings",
  "settings.set": "settings",
  "session.password": "settings",
  "update.check": "settings",
  "update.start": "settings",
  "update.status": "settings",
};

export type AppMessage = { webdesk?: number; id?: number; method?: string; params?: Record<string, unknown> };
type Reply = { result: unknown } | { error: BridgeError };

const DENIED: BridgeError = { code: "denied", message: "this app is not allowed to do that" };

/**
 * Stands between the apps and the system. An app's page asks the desktop; the desktop knows which app it is
 * by where the request came from (the window the window program opened for it, or in an ordinary browser
 * the frame the message came from), checks what that app is allowed, and only then passes the request on.
 */
export class Broker {
  /** A framed page says what its window holds, to be shown in the window's title. */
  onTitle: (page: Window, title: string) => void = () => undefined;
  /** One of the desktop's key combinations was pressed while an app's page had the keyboard. */
  onShortcut: (shortcut: Shortcut) => void = () => undefined;

  constructor(private readonly bridge: Bridge) {
    addEventListener("message", (event: MessageEvent<AppMessage>) => {
      const page = event.source as Window | null;
      const app = page && appOf(page);
      // The pages are opened from files, which have no address of their own to name here: who receives is this very window.
      if (page && app) void this.answer(app, event.data, (body) => page.postMessage(body, "*"), (title) => this.onTitle(page, title));
    });
  }

  /** What the page of `app` asked. `say` takes the answer back to it; `name` is told what it wants its window called. */
  async answer(app: App, message: AppMessage, say: (body: object) => void, name: (title: string) => void) {
    if (!message || message.webdesk !== 1 || typeof message.method !== "string" || typeof message.id !== "number") return;
    const reply = (body: Reply) => say({ webdesk: 1, id: message.id, ...body });

    const required = REQUIRED[message.method];
    const allowed = required === "any" || (required !== undefined && [required].flat().some((permission) => app.permissions.includes(permission)));
    if (!allowed) return reply({ error: DENIED });
    const params = message.params ?? {};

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
      name(String(params.title ?? "").slice(0, 80));
      return reply({ result: null });
    }

    try {
      reply({ result: await this.bridge.call(message.method, params) });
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
