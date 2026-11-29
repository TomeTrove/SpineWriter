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
  }

  export type EpubScript = (epub: Epub, ctx: ScriptContext) => void | Promise<void>;

  /** Identity helper that gives your script full type inference. */
  export function defineScript(script: EpubScript): EpubScript;
}

declare module "epub-scripter" {
  export * from "spinewriter";
}
