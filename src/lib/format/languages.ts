// Which formatter language a file uses, from its extension. XHTML and the other XML files use the
// XML parser, so self-closing tags, namespaces and the <?xml?> declaration are never rewritten as HTML.
import type { LanguageId } from "./options.ts";

const BY_EXTENSION: Record<string, LanguageId> = {
  xhtml: "xhtml",
  opf: "xml",
  ncx: "xml",
  smil: "xml",
  xml: "xml",
  xsl: "xml",
  svg: "xml",
  html: "html",
  htm: "html",
  css: "css",
  scss: "css",
  less: "css",
  json: "json",
  md: "markdown",
  markdown: "markdown",
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  ts: "javascript",
  yaml: "yaml",
  yml: "yaml",
};

export function extensionOf(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot <= 0 ? "" : name.slice(dot + 1).toLowerCase();
}

/** The formatter language for a file, or null when SpineWriter has no formatter for it. */
export function languageForPath(path: string): LanguageId | null {
  return BY_EXTENSION[extensionOf(path)] ?? null;
}

/** The Prettier parser for a file. TypeScript and the SCSS and Less variants get their own. */
export function parserFor(path: string, lang: LanguageId): string {
  const ext = extensionOf(path);
  switch (lang) {
    case "xhtml":
    case "xml":
      return "xml";
    case "html":
      return "html";
    case "css":
      return ext === "scss" ? "scss" : ext === "less" ? "less" : "css";
    case "json":
      return "json";
    case "markdown":
      return "markdown";
    case "javascript":
      return ext === "ts" ? "typescript" : "babel";
    case "yaml":
      return "yaml";
  }
}
