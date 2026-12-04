// The CSS that gives a chapter the Reader's appearance. Pure, so it can be tested. Every value comes from
// a fixed list in the settings (never free text), so no arbitrary CSS can reach a page.
import { READER_SIZE, type ReaderSettings } from "../format/options.ts";

const THEMES: Record<string, { bg: string; fg: string; link: string }> = {
  light: { bg: "#ffffff", fg: "#1a1a1a", link: "#0645ad" },
  sepia: { bg: "#f4ecd8", fg: "#3b2f1e", link: "#7a4a12" },
  dark: { bg: "#1e1e1e", fg: "#d4d4d4", link: "#6fb3ff" },
};

const FONTS: Record<string, string> = {
  serif: "Georgia, 'Times New Roman', serif",
  sans: "Arial, Helvetica, sans-serif",
  mono: "Consolas, 'Courier New', monospace",
};

const WIDTHS: Record<string, string> = { narrow: "28em", medium: "40em", wide: "56em" };

const ALIGNS: Record<string, string> = { left: "left", justify: "justify" };

/** Space at the left and right of the text. Top and bottom keep the book's own. */
const MARGINS: Record<string, string> = { small: "0.5em", medium: "1.5em", large: "3em" };

/** Blocks whose text takes the paragraph alignment. Headings keep their own. */
const TEXT_BLOCKS = "p, li, blockquote, dd, dt, td";

/**
 * The CSS for the Reader's settings. "Book default" settings add nothing, so an empty string means the
 * book's own look. `scope` replaces "html" and "body" with a selector for a preview box (the Settings page).
 */
export function appearanceCss(options: ReaderSettings, scope?: string): string {
  const root = scope ?? "html";
  const body = scope ?? "body";
  const rules: string[] = [];

  const theme = THEMES[options.theme];
  const font = FONTS[options.font];
  const spacing = options.lineSpacing > 0 ? String(options.lineSpacing) : "";
  const inner: string[] = [];
  if (theme) {
    rules.push(`${root}{background-color:${theme.bg} !important}`);
    inner.push(`color:${theme.fg} !important`, "background-color:transparent !important");
    rules.push(`${root} a{color:${theme.link} !important}`);
  }
  if (font) inner.push(`font-family:${font} !important`);
  if (spacing) inner.push(`line-height:${spacing} !important`);
  if (inner.length > 0) rules.push(`${root} *{${inner.join(";")}}`);

  if (options.textSize !== READER_SIZE.book) {
    const size = Math.min(READER_SIZE.max, Math.max(READER_SIZE.min, Math.round(options.textSize)));
    rules.push(`${root}{font-size:${size}% !important}`);
  }

  const width = WIDTHS[options.width];
  if (width) {
    rules.push(`${body}{max-width:${width} !important;margin-left:auto !important;margin-right:auto !important}`);
  }

  const margin = MARGINS[options.margins];
  if (margin) {
    rules.push(`${body}{padding-left:${margin} !important;padding-right:${margin} !important}`);
  }

  const align = ALIGNS[options.align];
  if (align) {
    const blocks = TEXT_BLOCKS.split(", ")
      .map((tag) => `${root} ${tag}`)
      .join(",");
    rules.push(`${blocks}{text-align:${align} !important}`);
  }

  return rules.join("\n");
}
