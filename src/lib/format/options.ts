// Formatter options: their types, defaults and how a settings file is read. No app imports, so
// Node can test this file. The settings store (src/lib/settings.svelte.ts) keeps the live copy.
// The formatter settings. They live in settings.json in the app data folder, so they can be
// backed up or shared. A file that is not valid JSON never replaces the last good settings.

/** Languages with their own formatting overrides. */
export const LANGUAGES = ["xhtml", "xml", "html", "css", "json", "markdown", "javascript", "yaml"] as const;
export type LanguageId = (typeof LANGUAGES)[number];

export interface FormatOptions {
  printWidth: number;
  tabWidth: number;
  useTabs: boolean;
  endOfLine: "lf" | "crlf";
  singleAttributePerLine: boolean;
  bracketSameLine: boolean;
  htmlWhitespaceSensitivity: "css" | "strict" | "ignore";
  xmlWhitespaceSensitivity: "strict" | "ignore";
  singleQuote: boolean;
  proseWrap: "preserve" | "always" | "never";
  insertFinalNewline: boolean;
}

/** Only the options that differ from the global ones need to be written. */
export type Overrides = Partial<Record<LanguageId, Partial<FormatOptions>>>;

/** The subjects offered as suggestions in the Metadata tab when the settings file has none. */
export const DEFAULT_SUBJECTS: readonly string[] = [
  "Fiction",
  "Non-fiction",
  "Biography & autobiography",
  "History",
  "Science",
  "Technology",
  "Mathematics",
  "Philosophy",
  "Religion & spirituality",
  "Psychology",
  "Self-help",
  "Business & economics",
  "Politics & society",
  "Education",
  "Health & fitness",
  "Cooking",
  "Travel",
  "Nature",
  "Art & design",
  "Music",
  "Poetry",
  "Drama",
  "Literary criticism",
  "Fantasy",
  "Science fiction",
  "Mystery & crime",
  "Romance",
  "Horror",
  "Thriller",
  "Historical fiction",
  "Children’s",
  "Young adult",
  "Reference",
  "Humour",
];

export interface Settings {
  version: 1;
  format: FormatOptions;
  overrides: Overrides;
  /** Subject suggestions for the Metadata tab. Any subject can still be typed. */
  subjects: string[];
}

export const DEFAULT_FORMAT: FormatOptions = {
  printWidth: 100,
  tabWidth: 2,
  useTabs: false,
  endOfLine: "lf",
  singleAttributePerLine: false,
  bracketSameLine: false,
  htmlWhitespaceSensitivity: "css",
  // "ignore" lays tags out on their own lines the way people expect. Only pre, textarea,
  // script and style contents are kept as written (see src/lib/format/format.ts).
  xmlWhitespaceSensitivity: "ignore",
  singleQuote: false,
  proseWrap: "preserve",
  insertFinalNewline: true,
};

export const DEFAULTS: Settings = {
  version: 1,
  format: { ...DEFAULT_FORMAT },
  overrides: {},
  subjects: [...DEFAULT_SUBJECTS],
};

/**
 * The subject suggestions from a parsed file: text entries, trimmed, without blanks or repeats
 * (case ignored). A value that is not a list gives the defaults; an empty list is kept, so
 * suggestions can be turned off.
 */
function readSubjects(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [...DEFAULT_SUBJECTS];
  const seen = new Set<string>();
  const subjects: string[] = [];
  for (const item of raw) {
    if (typeof item !== "string") continue;
    const subject = item.trim();
    const key = subject.toLowerCase();
    if (subject === "" || seen.has(key)) continue;
    seen.add(key);
    subjects.push(subject);
  }
  return subjects;
}

/** The type each option must have, so a bad value in the file falls back to its default. */
const TYPES: Record<keyof FormatOptions, "number" | "boolean" | string[]> = {
  printWidth: "number",
  tabWidth: "number",
  useTabs: "boolean",
  endOfLine: ["lf", "crlf"],
  singleAttributePerLine: "boolean",
  bracketSameLine: "boolean",
  htmlWhitespaceSensitivity: ["css", "strict", "ignore"],
  xmlWhitespaceSensitivity: ["strict", "ignore"],
  singleQuote: "boolean",
  proseWrap: ["preserve", "always", "never"],
  insertFinalNewline: "boolean",
};

function isValid(key: keyof FormatOptions, value: unknown): boolean {
  const type = TYPES[key];
  if (Array.isArray(type)) return typeof value === "string" && type.includes(value);
  if (type === "number") return typeof value === "number" && Number.isInteger(value) && value >= 1 && value <= 1000;
  return typeof type === "string" && typeof value === typeof true && type === "boolean";
}

/** Keeps the valid options from a parsed file, and takes defaults for the rest. */
function readOptions(raw: unknown, base: FormatOptions): FormatOptions {
  const out = { ...base };
  if (typeof raw !== "object" || raw === null) return out;
  for (const key of Object.keys(DEFAULT_FORMAT) as (keyof FormatOptions)[]) {
    const value = (raw as Record<string, unknown>)[key];
    if (value !== undefined && isValid(key, value)) (out as Record<string, unknown>)[key] = value;
  }
  return out;
}

/** Builds settings from parsed JSON. Anything invalid falls back to its default. */
export function fromJson(parsed: unknown): Settings {
  const root = typeof parsed === "object" && parsed !== null ? (parsed as Record<string, unknown>) : {};
  const format = readOptions(root.format, DEFAULT_FORMAT);
  const overrides: Overrides = {};
  const rawOverrides = (root.format as Record<string, unknown> | undefined)?.overrides ?? root.overrides;
  if (typeof rawOverrides === "object" && rawOverrides !== null) {
    for (const lang of LANGUAGES) {
      const raw = (rawOverrides as Record<string, unknown>)[lang];
      if (typeof raw === "object" && raw !== null) {
        const only: Partial<FormatOptions> = {};
        for (const key of Object.keys(raw) as (keyof FormatOptions)[]) {
          if (key in DEFAULT_FORMAT && isValid(key, (raw as Record<string, unknown>)[key])) {
            (only as Record<string, unknown>)[key] = (raw as Record<string, unknown>)[key];
          }
        }
        if (Object.keys(only).length > 0) overrides[lang] = only;
      }
    }
  }
  return { version: 1, format, overrides, subjects: readSubjects(root.subjects) };
}

