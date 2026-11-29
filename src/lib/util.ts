import type { Kind } from "./api";

/** Kinds that open in the CodeMirror text editor. */
export function isEditable(kind: Kind): boolean {
  return kind === "html" || kind === "css" || kind === "xml" || kind === "text";
}

/**
 * Entries shown as text but never changed. `mimetype` must stay exactly
 * "application/epub+zip", and the save code ignores edits to it.
 */
export function isReadOnly(name: string): boolean {
  return name === "mimetype" || name.endsWith("/mimetype");
}

/**
 * URL the reader iframe uses for an entry of the open book. The Rust `epub://`
 * protocol serves it. Windows (WebView2) uses http://epub.localhost, other
 * platforms use epub://localhost. Each path segment is encoded separately so the
 * slashes stay and relative links keep working.
 */
export function epubUrl(name: string): string {
  const isWindows = navigator.userAgent.includes("Windows");
  const base = isWindows ? "http://epub.localhost" : "epub://localhost";
  const path = name.split("/").map(encodeURIComponent).join("/");
  return `${base}/${path}`;
}

export function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

export function mimeFor(name: string): string {
  const ext = name.split(".").pop()?.toLowerCase() ?? "";
  switch (ext) {
    case "png":
      return "image/png";
    case "jpg":
    case "jpeg":
      return "image/jpeg";
    case "gif":
      return "image/gif";
    case "webp":
      return "image/webp";
    case "svg":
      return "image/svg+xml";
    default:
      return "application/octet-stream";
  }
}
