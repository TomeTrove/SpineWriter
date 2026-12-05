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

/**
 * URL for the standalone audio file (`audio`) or its cover (`cover`), served by the
 * `media://` protocol. Same origin scheme rule as `epubUrl`.
 */
export function mediaUrl(part: "audio" | "cover"): string {
  const isWindows = navigator.userAgent.includes("Windows");
  return isWindows ? `http://media.localhost/${part}` : `media://localhost/${part}`;
}

const AUDIO_EXTENSIONS = ["mp3", "wav", "m4a", "m4b", "aac", "ogg", "oga", "opus", "flac"];
const VIDEO_EXTENSIONS = ["mp4", "m4v", "webm", "ogv", "mov"];

function extensionOf(path: string): string {
  return path.split(/[\\/]/).pop()?.split(".").pop()?.toLowerCase() ?? "";
}

export function isAudioPath(path: string): boolean {
  return AUDIO_EXTENSIONS.includes(extensionOf(path));
}

export function isVideoPath(path: string): boolean {
  return VIDEO_EXTENSIONS.includes(extensionOf(path));
}

/** Audio or video: anything the player can play. */
export function isMediaPath(path: string): boolean {
  return isAudioPath(path) || isVideoPath(path);
}

export function isEpubPath(path: string): boolean {
  return path.toLowerCase().endsWith(".epub");
}

/** Word, OpenDocument, RTF and Kindle files: opened as a new EPUB built from them (see open_doc.rs). */
export const CONVERTIBLE_EXTENSIONS = ["docx", "odt", "rtf", "mobi", "azw", "azw3", "prc"];

export function isConvertiblePath(path: string): boolean {
  return CONVERTIBLE_EXTENSIONS.includes(extensionOf(path));
}

export const AUDIO_EXTENSION_LIST = AUDIO_EXTENSIONS;
export const VIDEO_EXTENSION_LIST = VIDEO_EXTENSIONS;

/** Seconds as m:ss, or h:mm:ss for an hour or more. */
export function formatTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "0:00";
  const total = Math.floor(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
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
