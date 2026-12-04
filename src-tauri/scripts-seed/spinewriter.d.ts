// Types for SpineWriter scripts. Scripts import from "spinewriter" (or "epub-scripter").
// Keep this file next to your scripts so your editor can check them.

declare module "spinewriter" {
  export interface ScriptContext {
    /** Path of the open EPUB on disk. */
    inputPath: string;
    /** File name only, e.g. "dune.epub". */
    fileName: string;
    /** True for a dry run: the script runs, but its changes are not applied. */
    dryRun: boolean;
    /** Messages shown in the Scripts tab log. */
    log(...args: unknown[]): void;
    /** Reports progress (0 to 1) and an optional message. */
    progress(fraction: number, message?: string): void;
    /** Writes a text file next to the open EPUB. Asks before replacing an existing file. */
    exportFile(name: string, text: string): Promise<void>;
    /**
     * Applies what the script has changed so far to the open book, as unsaved edits. Work applied here is kept
     * if the run is cancelled or fails later. Resolves with how many files were applied. Does nothing on a dry run.
     */
    checkpoint(): Promise<number>;
    /**
     * Applies what the script has changed so far, then saves the book to its file. Resolves when the file is written.
     * Does nothing on a dry run.
     */
    save(): Promise<void>;
    /**
     * Chrome, for web pages. Only when Settings allows scripts to use Chrome; each run is asked once.
     * A browser this script starts is closed when the run ends.
     */
    chrome: Chrome;
    /**
     * Asks the user for text while the script runs. Resolves with what they typed, or null if they
     * cancelled. `default` fills the box at first; `title` defaults to the script's file name.
     */
    prompt(message: string, options?: { title?: string; default?: string; okLabel?: string }): Promise<string | null>;
    /** Asks a yes or no question. Resolves true only when confirmed; cancelling is false. */
    confirm(message: string, options?: { title?: string; okLabel?: string }): Promise<boolean>;
    /**
     * Asks the user to pick one of the choices. A string choice is its own label. Resolves with the value
     * picked, or null if cancelled. `default` (one of the values) is selected at first.
     */
    choose(
      message: string,
      choices: (string | { value: string; label?: string })[],
      options?: { title?: string; default?: string; okLabel?: string },
    ): Promise<string | null>;
  }

  /** Starts Chrome, or attaches to one already running with a debugging port. */
  export interface Chrome {
    /** Starts Chrome with its own temporary profile. Headless means no window. */
    launch(options?: { headless?: boolean; port?: number; profile?: string }): Promise<Browser>;
    /** Attaches to Chrome started with --remote-debugging-port=<port>. Closing does not stop that browser. */
    connect(port: number): Promise<Browser>;
  }

  export interface Browser {
    /** Opens a page, at the given address when one is given. */
    newPage(url?: string): Promise<Page>;
    /** Stops the browser the script started; one the user started keeps running. */
    close(): Promise<void>;
  }

  export interface Page {
    /** Any Chrome DevTools Protocol command, e.g. send("Page.reload"). Resolves with its result. */
    send(method: string, params?: Record<string, unknown>, timeout?: number): Promise<any>;
    /** Runs a JavaScript expression in the page and returns its value. */
    evaluate<T = unknown>(expression: string): Promise<T>;
    /** Goes to an address and waits for the page to load. */
    goto(url: string, options?: { timeout?: number }): Promise<void>;
    /** Waits for the page to finish loading. */
    waitForLoad(timeout?: number): Promise<void>;
    /** Waits until an element matching the CSS selector exists. */
    waitFor(selector: string, options?: { timeout?: number }): Promise<void>;
    /** The page's HTML. */
    html(): Promise<string>;
    /** Visible text of the element matching a selector, or of the whole page. Null when nothing matches. */
    text(selector?: string): Promise<string | null>;
    /** The page's address. */
    url(): Promise<string>;
    /** The page's title. */
    title(): Promise<string>;
    /** Clicks the first element matching a selector. */
    click(selector: string): Promise<void>;
    /** Types text into the first input matching a selector, replacing its value. */
    type(selector: string, text: string): Promise<void>;
    /** The bytes of the file at a web address, fetched by the page (its session and cookies). */
    bytes(url: string): Promise<Uint8Array>;
    /** Closes this page. */
    close(): Promise<void>;
  }

  export interface ManifestItem {
    id: string;
    href: string;
    /** Archive path, e.g. "OEBPS/text/ch01.xhtml". */
    path: string;
    mediaType: string;
    properties: string[];
  }

  export interface TocEntry {
    title: string;
    href: string;
    path: string;
    children: TocEntry[];
  }

  export interface NameRule {
    find: string;
    replace: string;
    group?: string;
    intro?: string;
  }

  export interface NameReport {
    counts: Map<string, number>;
    intros: { group: string; find: string; replacement: string; chapter: string }[];
  }

  /** Editable XHTML DOM (cheerio, XML mode). */
  export type Dom = (selector?: unknown, ...rest: unknown[]) => any;

  export class Chapter {
    readonly id: string;
    readonly path: string;
    readonly href: string;
    /** Raw XHTML (read-only). */
    html(): Promise<string>;
    /** Plain text, whitespace collapsed (read-only). */
    text(): Promise<string>;
    /** Text with whitespace preserved (read-only). */
    rawText(): Promise<string>;
    /** Text of each paragraph-like block (read-only). */
    paragraphs(): Promise<string[]>;
    /** Editable DOM. Calling it marks the chapter to be written back. */
    dom(): Promise<Dom>;
    /** Replaces the whole chapter. */
    setHtml(xhtml: string): void;
    readonly loaded: boolean;
  }

  export class Epub {
    title: string | undefined;
    authors: string[];
    language: string | undefined;
    readonly identifier: string | undefined;
    getMeta(field: string): string[];
    setMeta(field: string, values: string | string[]): void;
    items(): ManifestItem[];
    spine(): ManifestItem[];
    chapters(): Chapter[];
    forEachChapter(fn: (chapter: Chapter, index: number) => void | Promise<void>): Promise<void>;
    toc(): Promise<TocEntry[]>;
    replaceText(search: string | RegExp, replacement: string): Promise<number>;
    replaceNames(rules: NameRule[]): Promise<NameReport>;
    readonly modified: boolean;
    listFiles(): string[];
    hasFile(path: string): boolean;
    readText(path: string): Promise<string>;
    readBinary(path: string): Promise<Uint8Array>;
    writeText(path: string, text: string): void;
    /**
     * Adds a new chapter at the end of the reading order: its file, its manifest entry and its
     * spine entry. `path` is where it goes in the book, e.g. "text/scraped.xhtml". Throws when the
     * book already has a file there. `xhtml` must be well-formed XHTML.
     */
    addChapter(path: string, xhtml: string, title?: string): void;
    /**
     * Adds an image (a page, or a cover with `cover: true`) at `path`, such as "OEBPS/images/p1.jpg".
     * The bytes are kept by the app until the run is applied, so long runs do not hold every image in
     * memory. Supported: jpg, jpeg, png, gif, webp, svg.
     */
    addImage(path: string, bytes: Uint8Array, options?: { cover?: boolean }): Promise<void>;
  }

  export type EpubScript = (epub: Epub, ctx: ScriptContext) => void | Promise<void>;

  /** Identity helper that gives your script full type inference. */
  export function defineScript(script: EpubScript): EpubScript;
}

declare module "epub-scripter" {
  export * from "spinewriter";
}
