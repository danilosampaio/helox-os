export type BridgeError = { code: string; message: string };
type Link = { send(text: string): void };
type Message = { id?: number; event?: string; pty?: number; data?: string; result?: unknown; error?: BridgeError };
type Pending = { resolve: (value: unknown) => void; reject: (error: BridgeError) => void };

const UNAVAILABLE: BridgeError = { code: "unavailable", message: "the service bridge is not reachable" };

/**
 * The shell's link to the service bridge: the program beside the desktop that reaches the system (files,
 * terminals). Only the shell holds it; apps ask through the shell, which decides what each one may do.
 */
export class Bridge {
  private socket: WebSocket | null = null;
  private window: Link | null = null;
  private opening: Promise<WebSocket> | null = null;
  private nextId = 1;
  private pending = new Map<number, Pending>();
  onEvent: (event: { event: string; pty?: number; code?: number | null }) => void = () => undefined;
  /** What a terminal printed. */
  onOutput: (pty: number, data: ArrayBuffer) => void = () => undefined;

  constructor(
    private readonly url: string | null,
    private readonly token: string | null,
  ) {}

  async call<T = unknown>(method: string, params: object = {}): Promise<T> {
    const link = this.throughWindow() ?? (await this.open());
    return this.send<T>(link, method, params);
  }

  /**
   * The way to the bridge on Redox: the desktop's window program, which marks the page when it has a line to
   * the bridge of its own. Requests are handed to it with an event and what the bridge says comes back as calls
   * of `__webdesk`. Only this page can do either: the pages of the apps, framed and of another origin, cannot.
   */
  private throughWindow(): Link | null {
    if (document.documentElement.dataset.webdeskBridge !== "window") return null;
    this.window ??= (() => {
      (window as unknown as { __webdesk: (message: Message) => void }).__webdesk = (message) => this.receive(message);
      return {
        // Left in an attribute of the document for the window program's script to take: what an event
        // carries with it does not reach that script.
        send: (text: string) => {
          document.documentElement.setAttribute("data-webdesk-ask", text);
          dispatchEvent(new Event("webdesk-ask"));
        },
      };
    })();
    return this.window;
  }

  private receive(body: Message) {
    if (body.event === "pty.data" && typeof body.data === "string" && body.pty !== undefined) {
      // What a terminal printed, as text of the bytes: turned back into them.
      const bytes = Uint8Array.from(atob(body.data), (letter) => letter.charCodeAt(0));
      return this.onOutput(body.pty, bytes.buffer);
    }
    if (body.event) return this.onEvent(body as { event: string });
    const waiting = body.id === undefined ? undefined : this.pending.get(body.id);
    if (!waiting) return;
    this.pending.delete(body.id!);
    if (body.error) waiting.reject(body.error);
    else waiting.resolve(body.result);
  }

  private send<T>(socket: Link, method: string, params: object): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      const id = this.nextId++;
      this.pending.set(id, { resolve: resolve as (value: unknown) => void, reject });
      socket.send(JSON.stringify({ id, method, params }));
    });
  }

  /** The way to the bridge from an ordinary browser, as when the shell is worked on: a WebSocket. Connects
   *  and presents the token, once; a link that dropped is made again by the next call. */
  private open(): Promise<WebSocket> {
    if (this.socket) return Promise.resolve(this.socket);
    if (!this.url || !this.token) return Promise.reject(UNAVAILABLE);
    const { url, token } = this;
    this.opening ??= new Promise<WebSocket>((resolve, reject) => {
      const socket = new WebSocket(url);
      socket.binaryType = "arraybuffer";
      socket.onopen = () => {
        // The engine on Redox only looks at what has arrived on a socket when it sends something itself, and
        // even then not always: an empty message twenty times a second, which the bridge ignores, together
        // with the empty ones the bridge keeps sending, keeps what the system says from waiting.
        const nudge = setInterval(() => (socket.readyState === WebSocket.OPEN ? socket.send(new Uint8Array(0)) : clearInterval(nudge)), 50);
        this.send(socket, "auth", { token }).then(() => {
          this.socket = socket;
          resolve(socket);
        }, reject);
      };
      socket.onmessage = (message) => {
        if (typeof message.data !== "string") {
          // Output of a terminal: four bytes with its number, then what it printed.
          const data = message.data as ArrayBuffer;
          // Shorter than that, it is the bridge's own beat (see below), with nothing to deliver.
          if (data.byteLength < 4) return;
          this.onOutput(new DataView(data).getUint32(0), data.slice(4));
          return;
        }
        this.receive(JSON.parse(message.data) as Message);
      };
      socket.onclose = () => {
        this.socket = null;
        this.opening = null;
        for (const waiting of this.pending.values()) waiting.reject(UNAVAILABLE);
        this.pending.clear();
        reject(UNAVAILABLE);
      };
    });
    return this.opening;
  }
}
