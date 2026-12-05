import type { Kind } from "../api";

// Archive paths: validation, folders, relative links and media types. No app imports.

const MEDIA_TYPES: Record<string, string> = {
  xhtml: "application/xhtml+xml",
  html: "application/xhtml+xml",
  xml: "application/xml",
  css: "text/css",
  svg: "image/svg+xml",
  smil: "application/smil+xml",
  ncx: "application/x-dtbncx+xml",
  opf: "application/oebps-package+xml",
  js: "application/javascript",
  txt: "text/plain",
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  ttf: "font/ttf",
  otf: "font/otf",
  woff: "font/woff",
  woff2: "font/woff2",
  mp3: "audio/mpeg",
  m4a: "audio/mp4",
  m4b: "audio/mp4",
  wav: "audio/wav",
  ogg: "audio/ogg",
  opus: "audio/ogg",
  flac: "audio/flac",
  mp4: "video/mp4",
  m4v: "video/mp4",
  webm: "video/webm",
  ogv: "video/ogg",
  mov: "video/quicktime",
};

export function extensionOf(path: string): string {
  const name = baseName(path);
  const dot = name.lastIndexOf(".");
  return dot <= 0 ? "" : name.slice(dot + 1).toLowerCase();
}

/** The EPUB media type for a file, from its extension. */
export function mediaTypeFor(path: string): string {
  return MEDIA_TYPES[extensionOf(path)] ?? "application/octet-stream";
}

/** Files that become spine items when added: XHTML documents. */
export function isChapterPath(path: string): boolean {
  const ext = extensionOf(path);
  return ext === "xhtml" || ext === "html";
}

export function dirOf(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i);
}

export function baseName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

export function joinPath(dir: string, name: string): string {
  return dir ? `${dir}/${name}` : name;
}

/**
 * Checks a path typed or dragged by the user. Returns the cleaned path, or an error for the
 * user to read. Paths are archive-relative and must not escape the book.
 */
export function validatePath(input: string): { ok: true; path: string } | { ok: false; error: string } {
  const path = input.trim().replace(/\\/g, "/").replace(/^\/+/, "").replace(/\/+$/, "");
  if (path === "") return { ok: false, error: "Enter a name." };
  const segments = path.split("/");
  for (const segment of segments) {
    if (segment === "" || segment === "." || segment === "..") {
      return { ok: false, error: `"${input}" has an empty or relative part.` };
    }
    if (/[:*?"<>|]/.test(segment) || /[\u0000-\u001f]/.test(segment)) {
      return { ok: false, error: `"${segment}" contains a character that is not allowed in a file name.` };
    }
  }
  return { ok: true, path };
}

/**
 * Resolves an href written in a file to an archive path. `dir` is the folder of the file that
 * contains the href. Fragments and queries are removed.
 */
export function resolveHref(dir: string, href: string): string {
  const path = href.split(/[?#]/)[0];
  const decoded = safeDecode(path);
  const parts: string[] = [];
  for (const segment of joinPath(dir, decoded).split("/")) {
    if (segment === "" || segment === ".") continue;
    if (segment === "..") parts.pop();
    else parts.push(segment);
  }
  return parts.join("/");
}

/** Relative href from a folder to an archive path, with each segment URL-encoded. */
export function relativeHref(fromDir: string, target: string): string {
  const from = fromDir ? fromDir.split("/") : [];
  const to = target.split("/");
  let common = 0;
  while (common < from.length && common < to.length - 1 && from[common] === to[common]) common++;
  const ups = from.length - common;
  const parts = [...Array(ups).fill(".."), ...to.slice(common)];
  return parts.map((segment) => encodeURIComponent(segment)).join("/");
}

/** A unique manifest id for a file name ("ch 1.xhtml" -> "ch-1"). */
export function manifestId(path: string, taken: Set<string>): string {
  let base = baseName(path).replace(/\.[^.]*$/, "").replace(/[^A-Za-z0-9_.-]+/g, "-");
  base = base.replace(/^-+|-+$/g, "") || "item";
  if (/^[0-9]/.test(base)) base = `id-${base}`;
  let id = base;
  for (let n = 2; taken.has(id); n++) id = `${base}-${n}`;
  return id;
}

function safeDecode(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

/** The entry kind the Rust side reports for a file name (mirrors `Kind::from_name` in epub.rs). */
export function kindFor(name: string): Kind {
  if (baseName(name) === "mimetype") return "text";
  switch (extensionOf(name)) {
    case "xhtml":
    case "html":
    case "htm":
      return "html";
    case "css":
      return "css";
    case "xml":
    case "opf":
    case "ncx":
      return "xml";
    case "txt":
    case "md":
    case "json":
    case "smil":
    case "js":
      return "text";
    case "png":
    case "jpg":
    case "jpeg":
    case "gif":
    case "webp":
    case "svg":
      return "image";
    case "ttf":
    case "otf":
    case "woff":
    case "woff2":
      return "font";
    case "mp3":
    case "m4a":
    case "m4b":
    case "wav":
    case "aac":
    case "ogg":
    case "oga":
    case "opus":
    case "flac":
      return "audio";
    case "mp4":
    case "m4v":
    case "webm":
    case "ogv":
    case "mov":
      return "video";
    default:
      return "other";
  }
}

/** True when `path` is `folder` itself or lies under it. The folder "" is the whole book. */
export function isInside(path: string, folder: string): boolean {
  if (folder === "") return true;
  return path === folder || path.startsWith(`${folder}/`);
}

/**
 * New paths for every name inside `from` once that folder becomes `to`. Files keep their
 * place in the folder tree, so subfolders move with their parent.
 */
export function folderMoves(names: string[], from: string, to: string): Map<string, string> {
  const moves = new Map<string, string>();
  for (const name of names) {
    if (isInside(name, from)) moves.set(name, joinPath(to, name.slice(from.length).replace(/^\//, "")));
  }
  return moves;
}

/** The file name without its extension, and the extension with its dot ("" for a name with none). */
export function splitName(name: string): { stem: string; ext: string } {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? { stem: name.slice(0, dot), ext: name.slice(dot) } : { stem: name, ext: "" };
}

/** Anything that can say whether an archive path is taken: a Set, or a predicate wrapped in one. */
export interface Taken {
  has(path: string): boolean;
}

/** A free path in `dir` for a copy of a file called `name`: "a.xhtml" becomes "a-copy.xhtml", then "a-copy-2.xhtml". */
export function freeCopyName(name: string, dir: string, taken: Taken): string {
  const { stem, ext } = splitName(name);
  let candidate = joinPath(dir, `${stem}-copy${ext}`);
  for (let n = 2; taken.has(candidate); n++) candidate = joinPath(dir, `${stem}-copy-${n}${ext}`);
  return candidate;
}

/** Where a pasted file goes: its own name in `dir` when that is free, else a copy name. */
export function pastedName(path: string, dir: string, taken: Taken): string {
  const own = joinPath(dir, baseName(path));
  return taken.has(own) ? freeCopyName(baseName(path), dir, taken) : own;
}

/** A free folder path for a copy of `folder` inside `parent`: "images" becomes "images-copy", then "images-copy-2". */
export function freeFolderCopy(folder: string, parent: string, taken: Taken): string {
  const name = baseName(folder);
  let candidate = joinPath(parent, `${name}-copy`);
  for (let n = 2; taken.has(candidate); n++) candidate = joinPath(parent, `${name}-copy-${n}`);
  return candidate;
}
