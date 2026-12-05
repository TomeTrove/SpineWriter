// Text-level edits to the package file (OPF). The rest of the file keeps its formatting.
import { dirOf, relativeHref, resolveHref } from "./paths.ts";

const ITEM = /<item\b[^>]*\/?>/g;
const ITEMREF = /<itemref\b[^>]*\/?>/g;

function attr(tag: string, name: string): string | undefined {
  const m = new RegExp(`\\s${name}\\s*=\\s*(["'])(.*?)\\1`).exec(tag);
  return m?.[2];
}

/** Manifest id of the item whose href (relative to the OPF) resolves to `path`. */
export function manifestIdFor(opf: string, opfPath: string, path: string): string | undefined {
  for (const tag of opf.match(ITEM) ?? []) {
    const href = attr(tag, "href");
    if (href !== undefined && resolveHref(dirOf(opfPath), href) === path) return attr(tag, "id");
  }
  return undefined;
}

/** Adds a manifest item (and optionally a spine entry at the end). Returns the new OPF text. */
export function addItem(
  opf: string,
  item: { id: string; path: string; mediaType: string; opfPath: string; spine: boolean },
): string {
  const href = relativeHref(dirOf(item.opfPath), item.path);
  const indent = /\n([ \t]+)<item\b/.exec(opf)?.[1] ?? "    ";
  // Insert after the last child line, before the closing tag's own line break and indent.
  const line = `\n${indent}<item id="${item.id}" href="${href}" media-type="${item.mediaType}"/>`;
  let out = opf.replace(/\n([ \t]*)<\/manifest>/, (_m, close: string) => `${line}\n${close}</manifest>`);
  if (item.spine) {
    const ref = `\n${indent}<itemref idref="${item.id}"/>`;
    out = out.replace(/\n([ \t]*)<\/spine>/, (_m, close: string) => `${ref}\n${close}</spine>`);
  }
  return out;
}

/**
 * Removes the manifest item for `path` and every spine reference to it. Returns the new text
 * and whether anything was removed.
 */
export function removeItem(opf: string, opfPath: string, path: string): { opf: string; removed: boolean } {
  const id = manifestIdFor(opf, opfPath, path);
  if (id === undefined) return { opf, removed: false };
  // Each removed tag takes its own leading line break and indent, so no other line changes.
  const drop = (tag: string) => attr(tag, "id") === id || attr(tag, "idref") === id;
  let out = opf.replace(/(\n[ \t]*)?<item\b[^>]*\/?>/g, (m) => (drop(m) ? "" : m));
  out = out.replace(/(\n[ \t]*)?<itemref\b[^>]*\/?>/g, (m) => (drop(m) ? "" : m));
  return { opf: out, removed: true };
}

/** Archive paths of every manifest item, resolved against the OPF folder. */
export function manifestPaths(opf: string, opfPath: string): string[] {
  return (opf.match(ITEM) ?? [])
    .map((tag) => attr(tag, "href"))
    .filter((href): href is string => href !== undefined)
    .map((href) => resolveHref(dirOf(opfPath), href));
}

/** Archive paths of the reading order: each spine itemref's manifest item, in spine order. */
export function spinePaths(opf: string, opfPath: string): string[] {
  const pathById = new Map<string, string>();
  for (const tag of opf.match(ITEM) ?? []) {
    const id = attr(tag, "id");
    const href = attr(tag, "href");
    if (id !== undefined && href !== undefined) pathById.set(id, resolveHref(dirOf(opfPath), href));
  }
  const paths: string[] = [];
  for (const tag of opf.match(ITEMREF) ?? []) {
    const path = pathById.get(attr(tag, "idref") ?? "");
    if (path !== undefined) paths.push(path);
  }
  return paths;
}

/** Every manifest id in use, so a new item can get a free one. */
export function manifestIds(opf: string): Set<string> {
  const ids = new Set<string>();
  for (const tag of opf.match(ITEM) ?? []) {
    const id = attr(tag, "id");
    if (id !== undefined) ids.add(id);
  }
  return ids;
}

/**
 * Where the book's table of contents is: the EPUB 3 nav document (the manifest item with the
 * `nav` property), or else the EPUB 2 NCX file named by `<spine toc="...">`. Undefined when neither.
 */
export function tocSource(opf: string, opfPath: string): { kind: "nav" | "ncx"; path: string } | undefined {
  const items = opf.match(ITEM) ?? [];
  const nav = items.find((tag) => (attr(tag, "properties") ?? "").split(/\s+/).includes("nav"));
  if (nav) {
    const href = attr(nav, "href");
    return href === undefined ? undefined : { kind: "nav", path: resolveHref(dirOf(opfPath), href) };
  }
  const spine = /<spine\b[^>]*>/.exec(opf)?.[0] ?? "";
  const ncxId = attr(spine, "toc");
  const ncx = ncxId === undefined ? undefined : items.find((tag) => attr(tag, "id") === ncxId);
  const href = ncx ? attr(ncx, "href") : undefined;
  return href === undefined ? undefined : { kind: "ncx", path: resolveHref(dirOf(opfPath), href) };
}

/** Archive path of the book's cover image, from `cover-image` (EPUB 3) or `<meta name="cover">` (EPUB 2). */
export function coverPath(opf: string, opfPath: string): string | undefined {
  const items = opf.match(ITEM) ?? [];
  const flagged = items.find((tag) => (attr(tag, "properties") ?? "").split(/\s+/).includes("cover-image"));
  const id = flagged
    ? attr(flagged, "id")
    : attr(/<meta\b[^>]*\bname\s*=\s*["']cover["'][^>]*\/?>/.exec(opf)?.[0] ?? "", "content");
  const item = flagged ?? items.find((tag) => attr(tag, "id") === id);
  const href = item ? attr(item, "href") : undefined;
  return href === undefined ? undefined : resolveHref(dirOf(opfPath), href);
}

/** Adds `token` to a space-separated attribute of a tag (creating the attribute if needed). */
function addToken(tag: string, name: string, token: string): string {
  const existing = attr(tag, name);
  if (existing !== undefined) {
    const tokens = new Set(existing.split(/\s+/).filter(Boolean));
    tokens.add(token);
    return replaceAttr(tag, name, [...tokens].join(" "));
  }
  return tag.replace(/(\s*\/?>)$/, ` ${name}="${token}"$1`);
}

/** Removes `token` from a space-separated attribute, dropping the attribute when it becomes empty. */
function removeToken(tag: string, name: string, token: string): string {
  const existing = attr(tag, name);
  if (existing === undefined || !existing.split(/\s+/).includes(token)) return tag;
  const rest = existing.split(/\s+/).filter((t) => t && t !== token);
  if (rest.length === 0) return tag.replace(new RegExp("\\s" + name + "\\s*=\\s*([\"'])[^\"']*\\1"), "");
  return replaceAttr(tag, name, rest.join(" "));
}

/** Sets the value of an existing attribute on a tag, keeping its quote style. */
function replaceAttr(tag: string, name: string, value: string): string {
  return tag.replace(new RegExp("(\\s" + name + "\\s*=\\s*)([\"'])(.*?)\\2"), (_m, pre: string, q: string) => pre + q + value + q);
}

/**
 * Makes `path` the book's cover (or removes the cover when `path` is null): the `cover-image`
 * property moves to that manifest item, and the EPUB 2 `<meta name="cover">` follows it.
 */
export function setCover(opf: string, opfPath: string, path: string | null): string {
  let out = opf.replace(ITEM, (tag) => removeToken(tag, "properties", "cover-image"));
  out = out.replace(/\n?[ \t]*<meta\b[^>]*\bname\s*=\s*["']cover["'][^>]*\/?>/g, "");
  if (path === null) return out;

  let id: string | undefined;
  out = out.replace(ITEM, (tag) => {
    const href = attr(tag, "href");
    if (href === undefined || resolveHref(dirOf(opfPath), href) !== path) return tag;
    id = attr(tag, "id");
    return addToken(tag, "properties", "cover-image");
  });
  if (id === undefined) return opf;
  const meta = `\n${/\n([ \t]*)<\/metadata>/.exec(out)?.[1] ?? "  "}<meta name="cover" content="${id}"/>`;
  return out.replace(/\n([ \t]*)<\/metadata>/, (_m, close: string) => `${meta}\n${close}</metadata>`);
}

/**
 * Adds a manifest item. A spine entry goes right after the reading-order entry of `afterPath` (the
 * original of a copy), or at the end when that file is not in the reading order.
 */
export function addItemAfter(
  opf: string,
  opfPath: string,
  item: { id: string; path: string; mediaType: string },
  options: { spine: boolean; afterPath: string | null },
): string {
  let out = addItem(opf, { ...item, opfPath, spine: false });
  if (!options.spine) return out;
  const indent = /\n([ \t]+)<item\b/.exec(out)?.[1] ?? "    ";
  const ref = `\n${indent}<itemref idref="${item.id}"/>`;
  const originId = options.afterPath ? manifestIdFor(out, opfPath, options.afterPath) : undefined;
  const original = originId === undefined ? undefined : new RegExp(`<itemref\\b[^>]*\\bidref\\s*=\\s*["']${escapeRegExp(originId)}["'][^>]*/?>`).exec(out)?.[0];
  if (original !== undefined) return out.replace(original, () => original + ref);
  return out.replace(/\n([ \t]*)<\/spine>/, (_m, close: string) => `${ref}\n${close}</spine>`);
}

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}
