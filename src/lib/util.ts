import type { Kind } from "./api";

/** Kinds that open in the CodeMirror text editor. */
export function isEditable(kind: Kind): boolean {
  return kind === "html" || kind === "css" || kind === "xml";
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
