// Finds and rewrites relative references (href, src, url(), ...) in book files.
// Only the reference text changes: everything else in the file is kept byte for byte.
import { dirOf, relativeHref, resolveHref } from "./paths.ts";

/** Files whose references are rewritten when something moves. */
export function hasReferences(path: string): boolean {
  return /\.(x?html?|xml|svg|smil|ncx|opf|css|js)$/i.test(path);
}

// Attribute references: href, src, poster, data, textref and xlink:href.
const ATTRIBUTE = /((?<=[\s<])(?:xlink:)?(?:href|src|poster|data|textref)\s*=\s*)(["'])([^"']*)\2/g;
// CSS: url(...) and @import "...".
const CSS_URL = /(url\(\s*)(["']?)([^"')]*?)\2(\s*\))/g;
const CSS_IMPORT = /(@import\s+)(["'])([^"']*)\2/g;

/** Calls `change` with each reference's raw text; `change` returns its replacement. */
function replaceRaw(text: string, change: (raw: string) => string): string {
  return text
    .replace(ATTRIBUTE, (_m, pre: string, q: string, raw: string) => `${pre}${q}${change(raw)}${q}`)
    .replace(CSS_URL, (_m, pre: string, q: string, raw: string, post: string) => `${pre}${q}${change(raw)}${q}${post}`)
    .replace(CSS_IMPORT, (_m, pre: string, q: string, raw: string) => `${pre}${q}${change(raw)}${q}`);
}

interface ParsedRef {
  /** The path part (no #fragment or ?query). */
  path: string;
  /** "#frag" or "?q" including the separator, or "". */
  suffix: string;
}

/** The part of a reference that points into the book, or null for links that are not book files. */
function parseRef(raw: string): ParsedRef | null {
  const value = raw.trim();
  if (value === "" || value.startsWith("#") || value.startsWith("/") || /^[a-z][a-z0-9+.-]*:/i.test(value)) {
    return null;
  }
  const cut = value.search(/[?#]/);
  const path = cut < 0 ? value : value.slice(0, cut);
  const suffix = cut < 0 ? "" : value.slice(cut);
  return path === "" ? null : { path, suffix };
}

/**
 * The text of `text` (a file at `oldPath`) after it moved to `newPath`. `mapTarget` gives the
 * new archive path of a referenced file, or null when that file did not move.
 */
export function rewriteRefs(
  text: string,
  paths: { oldPath: string; newPath: string },
  mapTarget: (target: string) => string | null,
): string {
  const oldDir = dirOf(paths.oldPath);
  const newDir = dirOf(paths.newPath);
  return replaceRaw(text, (raw) => {
    const parsed = parseRef(raw);
    if (!parsed) return raw;
    const target = resolveHref(oldDir, parsed.path);
    const moved = mapTarget(target);
    const finalTarget = moved ?? target;
    if (finalTarget === target && oldDir === newDir) return raw;
    return relativeHref(newDir, finalTarget) + parsed.suffix;
  });
}

/** The raw reference values in `text` (as written) that point at `target` when read from `filePath`. */
export function referencesTo(text: string, filePath: string, target: string): string[] {
  const found: string[] = [];
  const dir = dirOf(filePath);
  replaceRaw(text, (raw) => {
    const parsed = parseRef(raw);
    if (parsed && resolveHref(dir, parsed.path) === target) found.push(raw.trim());
    return raw;
  });
  return found;
}
