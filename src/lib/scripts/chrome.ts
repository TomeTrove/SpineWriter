// The Chrome API for scripts (`ctx.chrome`). It only sends requests: the browser itself is run by the
// app, which answers them over the Chrome DevTools Protocol (see src-tauri/src/chrome.rs). No
// imports, so Node can test this file with a fake request function.

/** The requests a script can make to the app for Chrome. */
export type ChromeMethod =
  | "chromeLaunch"
  | "chromeOpen"
  | "chromeConnect"
  | "chromeNewPage"
  | "chromeSend"
  | "chromeClosePage"
  | "chromeClose";

/** Makes one request to the app. Resolves with its result, or rejects with its error message. */
export type ChromeRequest = (method: ChromeMethod, args: unknown[]) => Promise<unknown>;

export interface LaunchOptions {
  /** Start Chrome without a window. Default false. */
  headless?: boolean;
  /**
   * A fixed debugging port. If Chrome is already listening on it, that Chrome is used (and left open);
   * otherwise Chrome is started on this port.
   */
  port?: number;
  /** A name for a profile that is kept between runs (logins and checks stay). Used with `port`. */
  profile?: string;
}

export interface WaitOptions {
  /** Milliseconds to wait before giving up. Default 30000. */
  timeout?: number;
}

const DEFAULT_TIMEOUT = 30_000;
/** Pages can take a long time to finish loading (ads, images, scripts), so navigation waits longer. */
const NAVIGATION_TIMEOUT = 90_000;
const POLL_INTERVAL = 250;

/** A string as a JavaScript literal, so selectors and text are never pasted into code unescaped. */
const literal = (value: string): string => JSON.stringify(value);

/** The value a page expression produced, or the error it threw. */
interface EvaluateReply {
  result?: { value?: unknown; description?: string };
  exceptionDetails?: { text?: string; exception?: { description?: string } };
}

/** One page (tab) in the browser. */
export class Page {
  private readonly id: string;
  private readonly request: ChromeRequest;

  constructor(id: string, request: ChromeRequest) {
    this.id = id;
    this.request = request;
  }

  /** Any Chrome DevTools Protocol command, for example `page.send("Page.reload")`. Resolves with its result. */
  send(method: string, params: Record<string, unknown> = {}, timeout = DEFAULT_TIMEOUT): Promise<any> {
    return this.request("chromeSend", [this.id, method, params, timeout]);
  }

  /** Runs a JavaScript expression in the page and returns its value (it may be a promise). */
  async evaluate<T = unknown>(expression: string): Promise<T> {
    const reply = (await this.send("Runtime.evaluate", {
      expression,
      returnByValue: true,
      awaitPromise: true,
    })) as EvaluateReply;
    if (reply.exceptionDetails) {
      const detail = reply.exceptionDetails.exception?.description ?? reply.exceptionDetails.text ?? "error";
      throw new Error(`The page script failed: ${detail}`);
    }
    return reply.result?.value as T;
  }

  /**
   * Goes to a web address and waits until that page has loaded. Until the new address is in place
   * the old page (often about:blank) still reports itself as loaded, so the address is waited for first.
   */
  async goto(url: string, options: WaitOptions = {}): Promise<void> {
    const timeout = options.timeout ?? NAVIGATION_TIMEOUT;
    const before = await this.url();
    const reply = await this.send("Page.navigate", { url }, timeout);
    if (reply?.errorText) throw new Error(`Could not open ${url}: ${reply.errorText}`);
    await poll(
      timeout,
      async () => {
        const state = await this.evaluate<{ href: string; ready: string }>(
          "({ href: location.href, ready: document.readyState })",
        );
        return state.ready === "complete" && (state.href !== before || before === url);
      },
      `${url} to load`,
    );
  }

  /** Waits until the page's document has finished loading. */
  async waitForLoad(timeout = DEFAULT_TIMEOUT): Promise<void> {
    await poll(timeout, async () => (await this.evaluate<string>("document.readyState")) === "complete", "the page to load");
  }

  /** Waits until an element matching a CSS selector exists. */
  async waitFor(selector: string, options: WaitOptions = {}): Promise<void> {
    const timeout = options.timeout ?? DEFAULT_TIMEOUT;
    await poll(
      timeout,
      () => this.evaluate<boolean>(`!!document.querySelector(${literal(selector)})`),
      `"${selector}" to appear`,
    );
  }

  /** The page's HTML, from the top element down. */
  html(): Promise<string> {
    return this.evaluate<string>("document.documentElement.outerHTML");
  }

  /** The visible text of the element matching a selector, or of the whole page when none is given. Null when nothing matches. */
  text(selector?: string): Promise<string | null> {
    if (selector === undefined) return this.evaluate<string>("document.body ? document.body.innerText : ''");
    return this.evaluate<string | null>(
      `(() => { const el = document.querySelector(${literal(selector)}); return el ? el.innerText : null; })()`,
    );
  }

  /** The page's address. */
  url(): Promise<string> {
    return this.evaluate<string>("location.href");
  }

  /** The page's title. */
  title(): Promise<string> {
    return this.evaluate<string>("document.title");
  }

  /** Clicks the first element matching a selector. Throws when none matches. */
  async click(selector: string): Promise<void> {
    const clicked = await this.evaluate<boolean>(
      `(() => { const el = document.querySelector(${literal(selector)}); if (!el) return false; el.click(); return true; })()`,
    );
    if (!clicked) throw new Error(`No element matches "${selector}" to click.`);
  }

  /** Types text into the first input matching a selector, replacing what it held. Throws when none matches. */
  async type(selector: string, text: string): Promise<void> {
    const typed = await this.evaluate<boolean>(
      `(() => {
        const el = document.querySelector(${literal(selector)});
        if (!el) return false;
        el.focus();
        el.value = ${literal(text)};
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return true;
      })()`,
    );
    if (!typed) throw new Error(`No element matches "${selector}" to type into.`);
  }

  /**
   * The bytes of the file at `url`, fetched by the page itself (so it uses the page's cookies and
   * session). Same-origin or CORS-enabled addresses only.
   */
  async bytes(url: string): Promise<Uint8Array> {
    const base64 = await this.evaluate<string>(`(async () => {
      const response = await fetch(${literal(url)}, { credentials: "include" });
      if (!response.ok) throw new Error("HTTP " + response.status + " for " + ${literal(url)});
      const buffer = new Uint8Array(await response.arrayBuffer());
      let binary = "";
      for (let i = 0; i < buffer.length; i += 0x8000) {
        binary += String.fromCharCode(...buffer.subarray(i, i + 0x8000));
      }
      return btoa(binary);
    })()`);
    const raw = atob(base64);
    const out = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
    return out;
  }

  /** Closes this page. */
  async close(): Promise<void> {
    await this.request("chromeClosePage", [this.id]);
  }
}

/** A browser the app is running or attached to. */
export class Browser {
  private readonly request: ChromeRequest;

  constructor(request: ChromeRequest) {
    this.request = request;
  }

  /** Opens a new page, at `url` when given. */
  async newPage(url = "about:blank"): Promise<Page> {
    const id = (await this.request("chromeNewPage", [url])) as string;
    return new Page(id, this.request);
  }

  /** Closes the browser. A browser the app started is stopped and its temporary profile removed; one the user started is left running. */
  async close(): Promise<void> {
    await this.request("chromeClose", []);
  }
}

/** `ctx.chrome`: start Chrome, or attach to one already running with a debugging port. */
export class ChromeApi {
  private readonly request: ChromeRequest;

  constructor(request: ChromeRequest) {
    this.request = request;
  }

  /**
   * Starts Chrome with its own temporary profile, so it never touches the user's sessions.
   * The browser is closed when the run ends.
   */
  async launch(options: LaunchOptions = {}): Promise<Browser> {
    if (options.port !== undefined) {
      await this.request("chromeOpen", [options.port, options.headless === true, options.profile ?? ""]);
    } else {
      await this.request("chromeLaunch", [options.headless === true]);
    }
    return new Browser(this.request);
  }

  /**
   * Attaches to a Chrome the user started with `--remote-debugging-port=<port>`. Attaching never
   * closes that browser.
   */
  async connect(port: number): Promise<Browser> {
    await this.request("chromeConnect", [port]);
    return new Browser(this.request);
  }
}

/** Calls `check` every POLL_INTERVAL until it returns true, or throws after `timeout` ms. */
async function poll(timeout: number, check: () => Promise<boolean>, waitingFor: string): Promise<void> {
  const deadline = Date.now() + timeout;
  for (;;) {
    if (await check()) return;
    if (Date.now() > deadline) throw new Error(`Timed out waiting for ${waitingFor}.`);
    await new Promise((resolve) => setTimeout(resolve, POLL_INTERVAL));
  }
}
