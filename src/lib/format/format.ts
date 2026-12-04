// Formats one file's text with Prettier. Plugins are loaded only for the language that is used,
// so the editor's startup cost does not change.
import type { Plugin } from "prettier";
import type { FormatOptions, LanguageId } from "./options.ts";
import { parserFor } from "./languages.ts";

export type FormatResult = { text: string } | { error: string };

/** Loads the Prettier plugins the language needs. */
async function pluginsFor(lang: LanguageId, parser: string): Promise<Plugin[]> {
  if (parser === "typescript") {
    return [await import("prettier/plugins/typescript"), await import("prettier/plugins/estree")] as Plugin[];
  }
  switch (lang) {
    case "xhtml":
    case "xml":
      return [(await import("@prettier/plugin-xml")).default] as Plugin[];
    case "html":
      return [await import("prettier/plugins/html")] as Plugin[];
    case "css":
      return [await import("prettier/plugins/postcss")] as Plugin[];
    case "json":
    case "javascript":
      return [await import("prettier/plugins/babel"), await import("prettier/plugins/estree")] as Plugin[];
    case "markdown":
      return [await import("prettier/plugins/markdown")] as Plugin[];
    case "yaml":
      return [await import("prettier/plugins/yaml")] as Plugin[];
  }
}

/** The Prettier options for one file, built from the settings for its language. */
export function prettierOptions(path: string, lang: LanguageId, options: FormatOptions) {
  const common = {
    parser: parserFor(path, lang),
    printWidth: options.printWidth,
    tabWidth: options.tabWidth,
    useTabs: options.useTabs,
    endOfLine: options.endOfLine,
  };
  switch (lang) {
    case "xhtml":
    case "xml":
      return {
        ...common,
        singleAttributePerLine: options.singleAttributePerLine,
        bracketSameLine: options.bracketSameLine,
        xmlWhitespaceSensitivity: options.xmlWhitespaceSensitivity,
      };
    case "html":
      return {
        ...common,
        singleAttributePerLine: options.singleAttributePerLine,
        bracketSameLine: options.bracketSameLine,
        htmlWhitespaceSensitivity: options.htmlWhitespaceSensitivity,
      };
    case "css":
    case "javascript":
      return { ...common, singleQuote: options.singleQuote };
    case "markdown":
      return { ...common, proseWrap: options.proseWrap };
    default:
      return common;
  }
}

/**
 * Puts a blank line between sibling paragraphs (<p> elements at the same indentation). Works on the
 * lines Prettier wrote, so it is applied after formatting. A blank line that is already there is kept,
 * so running it twice gives the same text. Keeps the file's line endings.
 */
export function spaceParagraphs(text: string): string {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const out: string[] = [];
  /** Indentation of the paragraph being read, when it runs over several lines. */
  let openIndent: string | null = null;
  /** Indentation of the paragraph that ended on the line before, when no other line came between. */
  let after: string | null = null;

  for (const line of text.split(/\r?\n/)) {
    const trimmed = line.trim();
    const indent = line.slice(0, line.length - line.trimStart().length);
    const startsParagraph = /^<p(?=[\s>/])/.test(trimmed);

    if (openIndent === null && startsParagraph && after === indent && out.length > 0 && out[out.length - 1].trim() !== "") {
      out.push("");
    }
    out.push(line);

    if (openIndent !== null) {
      if (/<\/p\s*>$/.test(trimmed)) {
        after = openIndent;
        openIndent = null;
      } else {
        after = null;
      }
      continue;
    }
    if (startsParagraph) {
      if (/^<p\b[^>]*\/>$/.test(trimmed) || /<\/p\s*>$/.test(trimmed)) {
        after = indent;
      } else {
        openIndent = indent;
        after = null;
      }
    } else {
      after = null;
    }
  }
  return out.join(eol);
}

// Elements whose contents must be kept exactly: reformatting their whitespace changes how they show.
const KEEP_CONTENT = /<(pre|textarea|script|style)\b([^>]*)>([\s\S]*?)<\/\1\s*>/g;
const hole = (i: number) => `__SWKEEP${i}__`;

/** Formats `text`. Returns the new text, or the reason the formatter could not run. */
export async function formatText(
  text: string,
  path: string,
  lang: LanguageId,
  options: FormatOptions,
): Promise<FormatResult> {
  try {
    const { format } = await import("prettier/standalone");
    const plugins = await pluginsFor(lang, parserFor(path, lang));
    // Markup files: the contents of pre, textarea, script and style are set aside, then put back.
    const kept: string[] = [];
    const markup = lang === "xhtml" || lang === "xml" || lang === "html";
    const masked = markup
      ? text.replace(KEEP_CONTENT, (_m, tag: string, attrs: string, inner: string) => {
          kept.push(inner);
          return `<${tag}${attrs}>${hole(kept.length - 1)}</${tag}>`;
        })
      : text;
    let out = await format(masked, { ...prettierOptions(path, lang, options), plugins });
    // Paragraph spacing runs before the held blocks go back, so nothing inside them is changed.
    if ((lang === "xhtml" || lang === "html") && options.blankLineBetweenParagraphs) {
      out = spaceParagraphs(out);
    }
    if (kept.length > 0) {
      const restored = out.replace(
        /<(pre|textarea|script|style)\b([^>]*)>\s*__SWKEEP(\d+)__\s*<\/\1\s*>/g,
        (_m, tag: string, attrs: string, i: string) => `<${tag}${attrs}>${kept[Number(i)]}</${tag}>`,
      );
      // Every held block must come back exactly once, or the file is left as it was.
      for (let i = 0; i < kept.length; i++) {
        if (restored.includes(hole(i))) {
          return { error: "could not keep the contents of a pre or script element" };
        }
      }
      out = restored;
    }
    // The setting decides whether the file ends with a newline.
    if (!options.insertFinalNewline) out = out.replace(/\r?\n$/, "");
    return { text: out };
  } catch (e) {
    return { error: (e as Error).message.split("\n")[0] };
  }
}
