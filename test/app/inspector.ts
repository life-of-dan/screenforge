// Drives the app's page through WebKit's inspector, which the app opens when it is built with
// `inspect` and started with WEBKIT_INSPECTOR_HTTP_SERVER.

type Reply = {
  result?: { result?: { value?: unknown; description?: string }; wasThrown?: boolean };
};

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

export class Page {
  private next = 1;
  private readonly waiting = new Map<number, (reply: Reply) => void>();

  private constructor(
    private readonly socket: WebSocket,
    private readonly target: string,
  ) {}

  static async open(address: string, seconds = 30): Promise<Page> {
    for (let attempt = 0; attempt < seconds * 4; attempt++) {
      const list = await fetch(`http://${address}/`)
        .then((response) => response.text())
        .catch(() => '');
      const path = /\/socket\/\d+\/\d+\/WebPage/.exec(list)?.[0];
      if (path) {
        return Page.connect(`ws://${address}${path}`);
      }
      await sleep(250);
    }
    throw new Error('the app opened no page');
  }

  private static connect(url: string): Promise<Page> {
    return new Promise((resolve, reject) => {
      const socket = new WebSocket(url);
      let page: Page | null = null;
      socket.onerror = () => reject(new Error(`no connection to ${url}`));
      socket.onmessage = (event) => {
        const message = JSON.parse(String(event.data));
        if (message.method === 'Target.targetCreated' && !page) {
          page = new Page(socket, message.params.targetInfo.targetId);
          resolve(page);
        } else if (message.method === 'Target.dispatchMessageFromTarget') {
          const reply = JSON.parse(message.params.message);
          page?.waiting.get(reply.id)?.(reply);
          page?.waiting.delete(reply.id);
        }
      };
    });
  }

  /** What an expression is now. It must be plain data, and not a promise. */
  async now<T>(expression: string): Promise<T> {
    const id = this.next++;
    const reply = await new Promise<Reply>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error(`the page hung on: ${expression}`)), 20_000);
      this.waiting.set(id, (message) => {
        clearTimeout(timer);
        resolve(message);
      });
      this.socket.send(
        JSON.stringify({
          id: this.next++,
          method: 'Target.sendMessageToTarget',
          params: {
            targetId: this.target,
            message: JSON.stringify({
              id,
              method: 'Runtime.evaluate',
              params: { expression, returnByValue: true },
            }),
          },
        }),
      );
    });
    const result = reply.result?.result;
    if (reply.result?.wasThrown) {
      throw new Error(`${expression}: ${result?.description}`);
    }
    return result?.value as T;
  }

  /** What a promise comes to. */
  async run<T>(expression: string, seconds = 60): Promise<T> {
    const key = `__run${this.next++}`;
    await this.now(
      `window.${key} = null; Promise.resolve().then(() => (${expression})).then(
        (value) => { window.${key} = { value: value === undefined ? null : value }; },
        (error) => { window.${key} = { error: String(error?.message ?? error) }; }); 0`,
    );
    const done = await this.until<{ value?: T; error?: string }>(`window.${key}`, seconds);
    if (done.error !== undefined) {
      throw new Error(done.error);
    }
    return done.value as T;
  }

  /** Waits until an expression is true of the page, and returns what it is. */
  async until<T>(expression: string, seconds = 20): Promise<T> {
    for (let attempt = 0; attempt < seconds * 10; attempt++) {
      const value = await this.now<T>(expression);
      if (value) {
        return value;
      }
      await sleep(100);
    }
    throw new Error(`waited ${seconds} s for: ${expression}`);
  }

  close(): void {
    this.socket.close();
  }
}
