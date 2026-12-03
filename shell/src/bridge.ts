export type BridgeError = { code: string; message: string };
type Pending = { resolve: (value: unknown) => void; reject: (error: BridgeError) => void };

const UNAVAILABLE: BridgeError = { code: "unavailable", message: "the service bridge is not reachable" };

/**
 * The shell's link to the service bridge: the program beside the desktop that reaches the system (files,
 * terminals). Only the shell holds it; apps ask through the shell, which decides what each one may do.
 */
export class Bridge {
  private socket: WebSocket | null = null;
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
    const socket = await this.open();
    return this.send<T>(socket, method, params);
  }

  private send<T>(socket: WebSocket, method: string, params: object): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      const id = this.nextId++;
      this.pending.set(id, { resolve: resolve as (value: unknown) => void, reject });
      socket.send(JSON.stringify({ id, method, params }));
    });
  }

  /** Connects and presents the token, once; a link that dropped is made again by the next call. */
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
        const body = JSON.parse(message.data) as { id?: number; event?: string; result?: unknown; error?: BridgeError };
        if (body.event) return this.onEvent(body as { event: string });
        const waiting = body.id === undefined ? undefined : this.pending.get(body.id);
        if (!waiting) return;
        this.pending.delete(body.id!);
        if (body.error) waiting.reject(body.error);
        else waiting.resolve(body.result);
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
