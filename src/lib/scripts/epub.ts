// Port of epub-scripter's Epub API. Reads go to the app (so scripts see unsaved edits),
// and writes are collected here until the script finishes. Nothing touches the disk.
import * as cheerio from "cheerio/slim";
import type { CheerioAPI } from "cheerio/slim";
import { parseNavDocument, parseNcx, type TocEntry } from "../reader/toc.ts";
import { manifestId, relativeHref } from "../files/paths.ts";
export type { TocEntry } from "../reader/toc.ts";

// Chapters are written back with explicit closing tags (<h2></h2>, not <h2/>).
const CHAPTER_LOAD_OPTIONS = { xml: { selfClosingTags: false } };
const XHTML_TYPES = new Set(["application/xhtml+xml", "text/html"]);
const WORD_CHAR = "\\p{L}\\p{N}_";

/** What the worker needs from the app. */
export interface Host {
  readText(path: string): Promise<string>;
  readBinary(path: string): Promise<Uint8Array>;
  /** Keeps a file's bytes in the app until the run's changes are applied. Resolves with where they are kept. */
  stash(bytes: Uint8Array, name: string): Promise<string>;
  log(message: string): void;
  progress(fraction: number, message?: string): void;
}

const escapeXml = (text: string): string =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** The media type of an image file, from its extension. Undefined for anything that is not an image. */
function imageMediaType(path: string): string | undefined {
  const ext = path.slice(path.lastIndexOf(".") + 1).toLowerCase();
  const types: Record<string, string> = {
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    png: "image/png",
    gif: "image/gif",
    webp: "image/webp",
    svg: "image/svg+xml",
  };
  return types[ext];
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

  readonly item: ManifestItem;
  private readonly epub: Epub;

  constructor(item: ManifestItem, epub: Epub) {
    this.item = item;
    this.epub = epub;
  }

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

  /** @internal Makes the current text the baseline, so only later edits count as changes. */
  rebase(): void {
    if (this.doc) this.baseline = this.doc.xml();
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
  /** Images added with addImage: book path to where the bytes are kept by the app. */
  private binary = new Map<string, string>();
  /** Chapters added with a title, to be listed in the book's table of contents when changes() runs. */
  private tocAdds: { path: string; title: string }[] = [];
  private readonly entryNames: Set<string>;
  private readonly host: Host;
  private readonly opfPath: string;

  private constructor(host: Host, opfPath: string, entries: string[]) {
    this.host = host;
    this.opfPath = opfPath;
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

  /**
   * Adds a new chapter at the end of the reading order: its file, its manifest entry and its spine
   * entry. `path` is where it goes in the book (for example "text/new.xhtml"). Throws when the book
   * already has a file at that path.
   */
  addChapter(path: string, xhtml: string, title?: string): void {
    const p = normalizePath(path);
    if (this.entryNames.has(p) || this.written.has(p)) {
      throw new Error(`${p} is already in the book.`);
    }
    const id = manifestId(p, new Set(this.manifestItems.map((item) => item.id)));
    const href = relativeHref(dirOf(this.opfPath), p);
    this.writeText(p, xhtml);
    this.opf("manifest").append(`<item id="${id}" href="${href}" media-type="application/xhtml+xml"/>`);
    this.opf("spine").append(`<itemref idref="${id}"/>`);
    this.opfDirty = true;
    this.manifestItems.push({ id, href, path: p, mediaType: "application/xhtml+xml", properties: [] });
    this.spineIds.push(id);
    if (title !== undefined && title.trim() !== "") this.tocAdds.push({ path: p, title: title.trim() });
  }

  /**
   * Adds an image to the book: a comic page, or a cover (`cover: true`). The bytes go to the app as
   * they are added, so a long run does not hold every image in memory; they are copied into the book
   * when the changes are saved.
   */
  async addImage(path: string, bytes: Uint8Array, options: { cover?: boolean } = {}): Promise<void> {
    const p = normalizePath(path);
    if (this.entryNames.has(p) || this.written.has(p) || this.binary.has(p)) {
      throw new Error(`${p} is already in the book.`);
    }
    const mediaType = imageMediaType(p);
    if (!mediaType) throw new Error(`${p} is not an image file (jpg, jpeg, png, gif, webp or svg).`);
    const kept = await this.host.stash(bytes, p.slice(p.lastIndexOf("/") + 1));
    const id = manifestId(p, new Set(this.manifestItems.map((item) => item.id)));
    const href = relativeHref(dirOf(this.opfPath), p);
    this.binary.set(p, kept);
    const properties = options.cover ? ` properties="cover-image"` : "";
    this.opf("manifest").append(`<item id="${id}" href="${href}" media-type="${mediaType}"${properties}/>`);
    if (options.cover) this.opf("metadata").append(`<meta name="cover" content="${id}"/>`);
    this.opfDirty = true;
    this.manifestItems.push({ id, href, path: p, mediaType, properties: options.cover ? ["cover-image"] : [] });
  }

  /** The images added with addImage: book path to where the app keeps their bytes. */
  binaryChanges(): Record<string, string> {
    return Object.fromEntries(this.binary);
  }

  /**
   * Lists the chapters added with a title in the book's table of contents: the EPUB 3 nav document
   * and, when the book has one, the EPUB 2 NCX. Edits are written into the book's text.
   */
  private async applyToc(): Promise<void> {
    if (this.tocAdds.length === 0) return;
    const pending = this.tocAdds.splice(0);
    const nav = this.manifestItems.find((item) => item.properties.includes("nav"));
    if (nav) {
      const text = await this.readText(nav.path);
      const items = pending
        .map((e) => `      <li><a href="${escapeXml(relativeHref(dirOf(nav.path), e.path))}">${escapeXml(e.title)}</a></li>`)
        .join("\n");
      const updated = text.replace(
        /(<nav\b[^>]*epub:type="toc"[\s\S]*?)(<\/ol>)/,
        (_match, before: string, close: string) => `${before}${items}\n    ${close}`,
      );
      if (updated !== text) this.writeText(nav.path, updated);
    }
    const ncx = this.manifestItems.find((item) => item.mediaType === "application/x-dtbncx+xml");
    if (ncx) {
      const text = await this.readText(ncx.path);
      const start = (text.match(/<navPoint\b/g) ?? []).length;
      const points = pending
        .map(
          (e, i) =>
            `    <navPoint id="np-${start + i + 1}" playOrder="${start + i + 1}"><navLabel><text>${escapeXml(e.title)}</text></navLabel><content src="${escapeXml(relativeHref(dirOf(ncx.path), e.path))}"/></navPoint>`,
        )
        .join("\n");
      const updated = text.replace(/<\/navMap>/, `${points}\n  </navMap>`);
      if (updated !== text) this.writeText(ncx.path, updated);
    }
  }

  writeBinary(): void {
    throw new Error("writeBinary is not supported in SpineWriter scripts. Use addImage for images.");
  }

  removeFile(): void {
    throw new Error("removeFile is not supported in SpineWriter scripts yet.");
  }

  // ------------------------------------------------------------- internals

  /**
   * @internal The changes not yet handed to the app, as `changes` and `binary`. Calling it again
   * returns the same changes until markApplied() is called.
   */
  async pendingChanges(): Promise<{ changes: Record<string, string>; binary: Record<string, string> }> {
    return { changes: await this.changes(), binary: this.binaryChanges() };
  }

  /**
   * @internal Called once the app has applied the changes from pendingChanges(). Moves the baselines
   * forward, so the next pendingChanges() returns only what the script changes from now on.
   */
  markApplied(): void {
    if (this.opfDirty) {
      this.opfBaseline = this.opf.xml();
      this.opfDirty = false;
    }
    // The applied text now lives in the book, so it is read from the app; the book's file list
    // gains the new files.
    for (const path of this.written.keys()) this.entryNames.add(path);
    for (const path of this.binary.keys()) this.entryNames.add(path);
    this.written.clear();
    this.binary.clear();
    for (const chapter of this.chapterCache.values()) chapter.rebase();
  }

  /** @internal Text of every file the script changed, keyed by entry name. */
  async changes(): Promise<Record<string, string>> {
    await this.applyToc();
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
