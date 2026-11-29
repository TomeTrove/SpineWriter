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

/** Every manifest id in use, so a new item can get a free one. */
export function manifestIds(opf: string): Set<string> {
  const ids = new Set<string>();
  for (const tag of opf.match(ITEM) ?? []) {
    const id = attr(tag, "id");
    if (id !== undefined) ids.add(id);
  }
  return ids;
}
