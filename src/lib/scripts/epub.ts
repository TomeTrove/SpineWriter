// Port of epub-scripter's Epub API. Reads go to the app (so scripts see unsaved edits),
// and writes are collected here until the script finishes. Nothing touches the disk.
import * as cheerio from "cheerio/slim";
import type { CheerioAPI } from "cheerio/slim";

// Chapters are written back with explicit closing tags (<h2></h2>, not <h2/>).
const CHAPTER_LOAD_OPTIONS = { xml: { selfClosingTags: false } };
const XHTML_TYPES = new Set(["application/xhtml+xml", "text/html"]);
const WORD_CHAR = "\\p{L}\\p{N}_";

/** What the worker needs from the app. */
export interface Host {
  readText(path: string): Promise<string>;
  readBinary(path: string): Promise<Uint8Array>;
  log(message: string): void;
  progress(fraction: number, message?: string): void;
}

export interface Layout {
  opfPath: string;
  entries: string[];
}

export interface ManifestItem {
  id: string;
  href: string;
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

export interface IntroApplication {
  group: string;
  find: string;
  replacement: string;
  chapter: string;
}

export interface NameReport {
  counts: Map<string, number>;
  intros: IntroApplication[];
}

interface AnyNode {
  type: string;
  name?: string;
  data?: string;
  children?: AnyNode[];
}

function normalizeName(value: string): string {
  return value.replace(/\s+/g, " ").replace(/’/g, "'").trim();
}

/** A spine document. Nothing is re-serialized unless dom() is called. */
export class Chapter {
  private doc?: CheerioAPI;
  /** Serialized state right after dom() loaded it; a change is any difference from this. */
  private baseline: string | undefined;

  constructor(
    readonly item: ManifestItem,
    private readonly epub: Epub,
  ) {}

  get id(): string {
    return this.item.id;
  }

  get path(): string {
    return this.item.path;
  }

  get href(): string {
    return this.item.href;
  }

  /** Raw XHTML source (read-only). */
  async html(): Promise<string> {
    if (this.doc) return this.doc.xml();
    return this.epub.readText(this.path);
  }

  /** Plain text of the chapter body, whitespace collapsed (read-only). */
  async text(): Promise<string> {
    return (await this.rawText()).replace(/\s+/g, " ").trim();
  }

  /** Decoded text with whitespace preserved (read-only). */
  async rawText(): Promise<string> {
    const $ = this.doc ?? cheerio.load(await this.html(), { xml: true });
    return $.root().text();
  }

  /** Editable DOM. Calling this marks the chapter to be written back, so only call it to edit. */
  async dom(): Promise<CheerioAPI> {
    if (!this.doc) {
      this.doc = cheerio.load(await this.epub.readText(this.path), CHAPTER_LOAD_OPTIONS);
      this.baseline = this.doc.xml();
    }
    return this.doc;
  }

  /** Text of each paragraph-like block (p, li, blockquote, td, dd), in order (read-only). */
  async paragraphs(): Promise<string[]> {
    const $ = this.doc ?? cheerio.load(await this.html(), { xml: true });
    const blocks = "p, li, blockquote, td, dd";
    return $(blocks)
      .toArray()
      .filter((el) => $(el).find(blocks).length === 0)
      .map((el) => $(el).text().replace(/\s+/g, " ").trim())
      .filter(Boolean);
  }

  /** True once dom() or setHtml() has been used. */
  get loaded(): boolean {
    return this.doc !== undefined;
  }

  /** Replace the whole chapter with new XHTML source. */
  setHtml(xhtml: string): void {
    this.doc = cheerio.load(xhtml, CHAPTER_LOAD_OPTIONS);
    this.baseline = undefined;
  }

  /** @internal Serialized chapter if it has been loaded, otherwise undefined. */
  serializeIfLoaded(): string | undefined {
    return this.doc?.xml();
  }

  /** @internal New text if the script changed this chapter, otherwise undefined. */
  changedText(): string | undefined {
    if (!this.doc) return undefined;
    const xml = this.doc.xml();
    return xml === this.baseline ? undefined : xml;
  }
}

/** An EPUB as seen by a script. Edits are collected and returned by changes(). */
export class Epub {
  private opf!: CheerioAPI;
  private opfBaseline = "";
  private opfDirty = false;
  private manifestItems: ManifestItem[] = [];
  private spineIds: string[] = [];
  private chapterCache = new Map<string, Chapter>();
  private written = new Map<string, string>();
  private readonly entryNames: Set<string>;

  private constructor(
    private readonly host: Host,
    private readonly opfPath: string,
    entries: string[],
  ) {
    this.entryNames = new Set(entries.map(normalizePath));
  }

  /** @internal Opens the book described by layout. */
  static async open(host: Host, layout: Layout): Promise<Epub> {
    const opfPath = normalizePath(layout.opfPath);
    const epub = new Epub(host, opfPath, layout.entries);
    epub.opf = cheerio.load(await host.readText(opfPath), { xml: true });
    epub.opfBaseline = epub.opf.xml();
    epub.parseManifest();
    return epub;
  }

  // ---------------------------------------------------------------- metadata

  getMeta(field: string): string[] {
    return this.dcElements(field).map((el) => this.opf(el).text().trim());
  }

  setMeta(field: string, values: string | string[]): void {
    const list = Array.isArray(values) ? values : [values];
    const existing = this.dcElements(field);
    const meta = this.opf("metadata");

    list.forEach((value, i) => {
      const el = existing[i];
      if (el) {
        this.opf(el).text(value);
      } else {
        meta.append(this.opf(`<dc:${field}></dc:${field}>`).text(value));
      }
    });
    existing.slice(list.length).forEach((el) => this.opf(el).remove());
    this.opfDirty = true;
  }

  get title(): string | undefined {
    return this.getMeta("title")[0];
  }
  set title(value: string) {
    this.setMeta("title", value);
  }

  get authors(): string[] {
    return this.getMeta("creator");
  }
  set authors(values: string[]) {
    this.setMeta("creator", values);
  }

  get language(): string | undefined {
    return this.getMeta("language")[0];
  }
  set language(value: string) {
    this.setMeta("language", value);
  }

  get identifier(): string | undefined {
    return this.getMeta("identifier")[0];
  }

  // --------------------------------------------------------- structure

  items(): ManifestItem[] {
    return [...this.manifestItems];
  }

  spine(): ManifestItem[] {
    const byId = new Map(this.manifestItems.map((item) => [item.id, item]));
    return this.spineIds.map((id) => byId.get(id)).filter((i): i is ManifestItem => !!i);
  }

  chapters(): Chapter[] {
    return this.spine()
      .filter((item) => XHTML_TYPES.has(item.mediaType) && !item.properties.includes("nav"))
      .map((item) => this.chapterFor(item));
  }

  async forEachChapter(fn: (chapter: Chapter, index: number) => void | Promise<void>): Promise<void> {
    const chapters = this.chapters();
    for (let i = 0; i < chapters.length; i++) {
      this.host.progress(i / chapters.length, `Chapter ${i + 1} of ${chapters.length}`);
      await fn(chapters[i], i);
    }
  }

  async toc(): Promise<TocEntry[]> {
    const nav = this.manifestItems.find((item) => item.properties.includes("nav"));
    if (nav) {
      return parseNavDocument(await this.readText(nav.path), nav.path);
    }
    const ncxId = this.opf("spine").attr("toc");
    const ncx = this.manifestItems.find((item) => item.id === ncxId);
    if (ncx) {
      return parseNcx(await this.readText(ncx.path), ncx.path);
    }
    return [];
  }

  async replaceText(search: string | RegExp, replacement: string): Promise<number> {
    const flags = typeof search === "string" ? "g" : search.flags.includes("g") ? search.flags : search.flags + "g";
    const source = typeof search === "string" ? escapeRegExp(search) : search.source;
    const pattern = new RegExp(source, flags);
    const probe = new RegExp(source, flags.replace("g", ""));

    let count = 0;
    for (const chapter of this.chapters()) {
      if (!probe.test(await chapter.rawText())) continue;
      const $ = await chapter.dom();
      walkText($.root()[0] as unknown as AnyNode, (node) => {
        const data = node.data ?? "";
        const matches = data.match(pattern);
        if (matches) {
          count += matches.length;
          node.data = data.replace(pattern, replacement);
        }
      });
    }
    return count;
  }

  /**
   * Rename names across the book in one pass. See epub-scripter's README ("Renaming names"):
   * whole-word, case-sensitive, longest name wins, one intro per group, TOC kept consistent.
   */
  async replaceNames(rules: NameRule[]): Promise<NameReport> {
    const byKey = new Map<string, NameRule>();
    const counts = new Map<string, number>();
    for (const rule of rules) {
      const key = normalizeName(rule.find);
      if (!key) continue;
      byKey.set(key, rule);
      counts.set(rule.find, 0);
    }

    const groupIntro = new Map<string, { find: string; replacement: string }>();
    for (const rule of rules) {
      if (!rule.intro) continue;
      const group = normalizeName(rule.group ?? rule.find);
      const find = normalizeName(rule.find);
      const current = groupIntro.get(group);
      if (!current || find.length > current.find.length) {
        groupIntro.set(group, { find, replacement: rule.intro });
      }
    }

    const keys = [...byKey.keys()].sort((a, b) => b.length - a.length);
    if (keys.length === 0) return { counts, intros: [] };

    const alternation = keys
      .map((key) => key.split(" ").map(escapeRegExp).join("\\s+").replace(/'/g, "['\u2019]"))
      .join("|");
    const pattern = new RegExp(`(?<![${WORD_CHAR}])(?:${alternation})(?![${WORD_CHAR}])`, "gu");
    const probe = new RegExp(pattern.source, "u");

    const intros: IntroApplication[] = [];
    const introUsed = new Set<string>();

    const replaceMatch = (matched: string, chapterPath: string, plainOnly: boolean): string => {
      const rule = byKey.get(normalizeName(matched));
      if (!rule) return matched;

      counts.set(rule.find, (counts.get(rule.find) ?? 0) + 1);
      const group = normalizeName(rule.group ?? rule.find);
      const intro = groupIntro.get(group);
      if (intro && !plainOnly && !introUsed.has(group)) {
        introUsed.add(group);
        intros.push({ group, find: rule.find, replacement: intro.replacement, chapter: chapterPath });
        return intro.replacement;
      }
      return rule.replace;
    };

    const tocItems = this.manifestItems.filter((item) => item.properties.includes("nav"));
    const ncxId = this.opf("spine").attr("toc");
    const ncx = this.manifestItems.find((item) => item.id === ncxId);
    if (ncx) tocItems.push(ncx);
    const tocPaths = new Set(tocItems.map((item) => item.path));

    for (const chapter of this.chapters()) {
      if (tocPaths.has(chapter.path)) continue;
      if (!probe.test(await chapter.rawText())) continue;
      const $ = await chapter.dom();
      walkTextWithHeadings($.root()[0] as unknown as AnyNode, false, (node, inHeading) => {
        const data = node.data ?? "";
        const replaced = data.replace(pattern, (m) => replaceMatch(m, chapter.path, inHeading));
        if (replaced !== data) node.data = replaced;
      });
    }

    for (const item of tocItems) {
      const $ = cheerio.load(await this.readText(item.path), { xml: true });
      let changed = false;
      walkTextWithHeadings($.root()[0] as unknown as AnyNode, true, (node) => {
        const data = node.data ?? "";
        const replaced = data.replace(pattern, (m) => replaceMatch(m, item.path, true));
        if (replaced !== data) {
          node.data = replaced;
          changed = true;
        }
      });
      if (changed) this.writeText(item.path, $.xml());
    }

    return { counts, intros };
  }

  /** True if anything has been changed in this session. */
  get modified(): boolean {
    return this.written.size > 0 || this.opfDirty || [...this.chapterCache.values()].some((c) => c.loaded);
  }

  // ------------------------------------------------------------- raw files

  listFiles(): string[] {
    return [...new Set([...this.entryNames, ...this.written.keys()])];
  }

  hasFile(path: string): boolean {
    return this.listFiles().includes(normalizePath(path));
  }

  async readText(path: string): Promise<string> {
    const p = normalizePath(path);
    const written = this.written.get(p);
    if (written !== undefined) return written;
    if (p === this.opfPath && this.opfDirty) return this.opf.xml();
    const serialized = this.chapterCache.get(p)?.serializeIfLoaded();
    if (serialized !== undefined) return serialized;
    if (!this.entryNames.has(p)) throw new Error(`File not found in EPUB: ${p}`);
    return this.host.readText(p);
  }

  async readBinary(path: string): Promise<Uint8Array> {
    const p = normalizePath(path);
    const written = this.written.get(p);
    if (written !== undefined) return new TextEncoder().encode(written);
    if (!this.entryNames.has(p)) throw new Error(`File not found in EPUB: ${p}`);
    return this.host.readBinary(p);
  }

  /** Add or overwrite a text file inside the EPUB (e.g. a stylesheet). */
  writeText(path: string, text: string): void {
    const p = normalizePath(path);
    if (p === this.opfPath) {
      throw new Error("Edit the package file with setMeta() rather than writeText().");
    }
    this.chapterCache.delete(p);
    this.written.set(p, text);
  }

  writeBinary(): void {
    throw new Error("writeBinary is not supported in SpineWriter scripts yet.");
  }

  removeFile(): void {
    throw new Error("removeFile is not supported in SpineWriter scripts yet.");
  }

  // ------------------------------------------------------------- internals

  /** @internal Text of every file the script changed, keyed by entry name. */
  async changes(): Promise<Record<string, string>> {
    const out: Record<string, string> = {};
    if (this.opfDirty) {
      const xml = this.opf.xml();
      if (xml !== this.opfBaseline) out[this.opfPath] = xml;
    }
    for (const chapter of this.chapterCache.values()) {
      const text = chapter.changedText();
      if (text !== undefined) out[chapter.path] = text;
    }
    for (const [path, text] of this.written) {
      if (this.entryNames.has(path) && text === (await this.host.readText(path))) continue;
      out[path] = text;
    }
    return out;
  }

  private dcElements(field: string) {
    return this.opf("metadata")
      .children()
      .toArray()
      .filter((el) => (el as unknown as { name: string }).name === `dc:${field}`);
  }

  private parseManifest(): void {
    const $ = this.opf;
    const dir = dirOf(this.opfPath);

    this.manifestItems = $("manifest > item")
      .toArray()
      .map((el) => {
        const $el = $(el);
        const href = $el.attr("href") ?? "";
        return {
          id: $el.attr("id") ?? "",
          href,
          path: joinPath(dir, safeDecode(href)),
          mediaType: $el.attr("media-type") ?? "",
          properties: ($el.attr("properties") ?? "").split(/\s+/).filter(Boolean),
        };
      });

    this.spineIds = $("spine > itemref")
      .toArray()
      .filter((el) => $(el).attr("linear") !== "no")
      .map((el) => $(el).attr("idref") ?? "");
  }

  private chapterFor(item: ManifestItem): Chapter {
    let chapter = this.chapterCache.get(item.path);
    if (!chapter) {
      chapter = new Chapter(item, this);
      this.chapterCache.set(item.path, chapter);
    }
    return chapter;
  }
}

function parseNavDocument(xhtml: string, navPath: string): TocEntry[] {
  const $ = cheerio.load(xhtml, { xml: true });
  const navs = $("nav").toArray();
  const toc = navs.find((el) => $(el).attr("epub:type") === "toc") ?? navs[0];
  if (!toc) return [];

  const readList = (ol: ReturnType<CheerioAPI>): TocEntry[] =>
    ol
      .children("li")
      .toArray()
      .map((li) => {
        const $li = $(li);
        const label = $li.children("a, span").first();
        const href = label.attr("href") ?? "";
        return {
          title: cleanTitle(label.text()),
          href,
          path: resolveHref(navPath, href),
          children: readList($li.children("ol").first()),
        };
      });

  return readList($(toc).children("ol").first());
}

function parseNcx(xml: string, ncxPath: string): TocEntry[] {
  const $ = cheerio.load(xml, { xml: true });

  const readPoints = (parent: ReturnType<CheerioAPI>): TocEntry[] =>
    parent
      .children("navPoint")
      .toArray()
      .map((point) => {
        const $point = $(point);
        const href = $point.children("content").first().attr("src") ?? "";
        return {
          title: cleanTitle($point.children("navLabel").first().text()),
          href,
          path: resolveHref(ncxPath, href),
          children: readPoints($point),
        };
      });

  return readPoints($("navMap").first());
}

function resolveHref(basePath: string, href: string): string {
  const file = href.split("#")[0];
  return joinPath(dirOf(basePath), safeDecode(file));
}

function cleanTitle(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

function walkTextWithHeadings(
  node: AnyNode,
  inHeading: boolean,
  visit: (node: AnyNode, inHeading: boolean) => void,
): void {
  for (const child of node.children ?? []) {
    if (child.type === "text") {
      visit(child, inHeading);
    } else {
      const heading = inHeading || (child.type === "tag" && /^h[1-6]$/i.test(child.name ?? ""));
      walkTextWithHeadings(child, heading, visit);
    }
  }
}

function walkText(node: AnyNode, visit: (node: AnyNode) => void): void {
  for (const child of node.children ?? []) {
    if (child.type === "text") visit(child);
    else walkText(child, visit);
  }
}

/** Archive-relative path with forward slashes, no leading slash, "." and ".." resolved. */
function normalizePath(path: string): string {
  const parts: string[] = [];
  for (const segment of path.replace(/\\/g, "/").split("/")) {
    if (!segment || segment === ".") continue;
    if (segment === "..") parts.pop();
    else parts.push(segment);
  }
  return parts.join("/");
}

function dirOf(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i);
}

function joinPath(dir: string, relative: string): string {
  return normalizePath(dir ? `${dir}/${relative}` : relative);
}

function safeDecode(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}
