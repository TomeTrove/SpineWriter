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
  /** A blank line between sibling paragraphs. XHTML and HTML only. */
  blankLineBetweenParagraphs: boolean;
}

/** Only the options that differ from the global ones need to be written. */
export type Overrides = Partial<Record<LanguageId, Partial<FormatOptions>>>;

/**
 * A subject suggestion. `label` is the heading. `authority` names the scheme it comes from (for
 * example "BISAC") and `term` is its code in that scheme. A term is only kept with an authority,
 * as EPUB 3 §5.5.3.2.5 requires.
 */
export interface SubjectEntry {
  label: string;
  authority?: string;
  term?: string;
}

/** A contributor role: its MARC relator code (three lowercase letters) and the label shown for it. */
export interface RoleEntry {
  code: string;
  label: string;
}

/** Values pre-filled when a new book is created. */
export interface NewBookDefaults {
  language: string;
  rights: string;
}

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
  "Reference",
  "Humour",
];

/** Subject schemes offered when naming a subject's authority. Any scheme (even a URL) can be typed. */
export const DEFAULT_SUBJECT_SCHEMES: readonly string[] = ["BISAC", "Thema"];

/** The contributor roles offered in the Metadata tab. Authors are always first. */
export const DEFAULT_ROLES: readonly RoleEntry[] = [
  { code: "aut", label: "Author" },
  { code: "nrt", label: "Narrator" },
  { code: "trl", label: "Translator" },
  { code: "ill", label: "Illustrator" },
  { code: "edt", label: "Editor" },
];

export const DEFAULT_NEW_BOOK: NewBookDefaults = { language: "en", rights: "" };

export interface Settings {
  version: 1;
  format: FormatOptions;
  overrides: Overrides;
  /** Subject suggestions for the Metadata tab. Any subject can still be typed. */
  subjects: SubjectEntry[];
  /** Scheme names offered for a subject's authority. */
  subjectSchemes: string[];
  /** Contributor roles offered for people in the Metadata tab. */
  roles: RoleEntry[];
  newBook: NewBookDefaults;
  /** Scripts that drive Chrome: whether they may at all, and where Chrome is (empty to find it). */
  scripts: ScriptSettings;
}

export interface ScriptSettings {
  allowChrome: boolean;
  chromePath: string;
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
  blankLineBetweenParagraphs: true,
};

/**
 * The top-level BISAC categories (BISG, 2025 edition), each with its top-level code. They are
 * suggested with the scheme "BISAC".
 */
export const BISAC_DEFAULTS: readonly { label: string; term: string }[] = [
  { label: "Fiction", term: "FIC000000" },
  { label: "Biography & Autobiography", term: "BIO000000" },
  { label: "History", term: "HIS000000" },
  { label: "Business & Economics", term: "BUS000000" },
  { label: "Cooking", term: "CKB000000" },
  { label: "Computers", term: "COM000000" },
  { label: "Health & Fitness", term: "HEA000000" },
  { label: "Juvenile Fiction", term: "JUV000000" },
  { label: "Juvenile Nonfiction", term: "JNF000000" },
  { label: "Young Adult Fiction", term: "YAF000000" },
  { label: "Young Adult Nonfiction", term: "YAN000000" },
  { label: "Science", term: "SCI000000" },
  { label: "Mathematics", term: "MAT000000" },
  { label: "Medical", term: "MED000000" },
  { label: "Philosophy", term: "PHI000000" },
  { label: "Psychology", term: "PSY000000" },
  { label: "Religion", term: "REL000000" },
  { label: "Self-Help", term: "SEL000000" },
  { label: "Poetry", term: "POE000000" },
  { label: "Drama", term: "DRA000000" },
  { label: "Literary Criticism", term: "LIT000000" },
  { label: "Education", term: "EDU000000" },
  { label: "Travel", term: "TRV000000" },
  { label: "Nature", term: "NAT000000" },
  { label: "Art", term: "ART000000" },
];

/**
 * Thema (EDItEUR, version 1.7) codes for headings that have no BISAC category. Checked against
 * the Thema section pages.
 */
export const THEMA_DEFAULTS: readonly { label: string; term: string }[] = [
  { label: "Technology", term: "TB" },
  { label: "Politics & society", term: "JP" },
  { label: "Music", term: "AV" },
  { label: "Religion & spirituality", term: "QR" },
  { label: "Fantasy", term: "FM" },
  { label: "Science fiction", term: "FL" },
  { label: "Mystery & crime", term: "FF" },
  { label: "Romance", term: "FR" },
  { label: "Horror", term: "FK" },
  { label: "Thriller", term: "FH" },
  { label: "Historical fiction", term: "FV" },
  { label: "Reference", term: "GB" },
  { label: "Humour", term: "FU" },
];

/**
 * The built-in suggestions in one sorted list, with each heading once. A heading that is a BISAC
 * category keeps its BISAC code; otherwise a heading that has a Thema code keeps that. Other
 * headings stay plain.
 */
export function defaultSubjects(): SubjectEntry[] {
  const bisac = new Set(BISAC_DEFAULTS.map((s) => s.label.toLowerCase()));
  const thema = THEMA_DEFAULTS.filter((s) => !bisac.has(s.label.toLowerCase()));
  const coded = new Set([...bisac, ...thema.map((s) => s.label.toLowerCase())]);
  const plain: SubjectEntry[] = DEFAULT_SUBJECTS.filter((label) => !coded.has(label.toLowerCase())).map((label) => ({ label }));
  const bisacEntries: SubjectEntry[] = BISAC_DEFAULTS.map(({ label, term }) => ({ label, authority: "BISAC", term }));
  const themaEntries: SubjectEntry[] = thema.map(({ label, term }) => ({ label, authority: "Thema", term }));
  return [...plain, ...bisacEntries, ...themaEntries].sort((a, b) => a.label.localeCompare(b.label));
}

export const DEFAULT_SCRIPTS: ScriptSettings = { allowChrome: false, chromePath: "" };

export const DEFAULTS: Settings = {
  version: 1,
  format: { ...DEFAULT_FORMAT },
  overrides: {},
  subjects: defaultSubjects(),
  subjectSchemes: [...DEFAULT_SUBJECT_SCHEMES],
  roles: DEFAULT_ROLES.map((r) => ({ ...r })),
  newBook: { ...DEFAULT_NEW_BOOK },
  scripts: { ...DEFAULT_SCRIPTS },
};

/** A trimmed text value, or undefined when it is not text or is blank. */
function cleanText(value: unknown): string | undefined {
  if (typeof value !== "string") return undefined;
  const trimmed = value.trim();
  return trimmed === "" ? undefined : trimmed;
}

/** Identity used to drop repeats. Case counts only when a scheme gives the heading its meaning. */
function subjectKey(s: SubjectEntry): string {
  const label = s.authority ? s.label : s.label.toLowerCase();
  return JSON.stringify([label, s.authority ?? "", s.term ?? ""]);
}

/** One subject from a string (a heading) or an object. Returns null when it has no heading. */
function readSubject(item: unknown): SubjectEntry | null {
  if (typeof item === "string") {
    const label = cleanText(item);
    return label ? { label } : null;
  }
  if (typeof item !== "object" || item === null) return null;
  const raw = item as Record<string, unknown>;
  const label = cleanText(raw.label);
  if (!label) return null;
  const authority = cleanText(raw.authority);
  // A term is only meaningful within a scheme (EPUB 3 §5.5.3.2.5), so it is dropped without one.
  const term = authority ? cleanText(raw.term) : undefined;
  const entry: SubjectEntry = { label };
  if (authority) entry.authority = authority;
  if (term) entry.term = term;
  return entry;
}

/**
 * The subject suggestions from a parsed file: trimmed, without blanks or repeats. A value that
 * is not a list gives the defaults; an empty list is kept, so suggestions can be turned off.
 */
function readSubjects(raw: unknown): SubjectEntry[] {
  if (!Array.isArray(raw)) return defaultSubjects();
  const seen = new Set<string>();
  const subjects: SubjectEntry[] = [];
  for (const item of raw) {
    const entry = readSubject(item);
    if (!entry) continue;
    const key = subjectKey(entry);
    if (seen.has(key)) continue;
    seen.add(key);
    subjects.push(entry);
  }
  return subjects;
}

/** Scheme names: trimmed text, without blanks or repeats (case ignored). */
function readSchemes(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [...DEFAULT_SUBJECT_SCHEMES];
  const seen = new Set<string>();
  const schemes: string[] = [];
  for (const item of raw) {
    const scheme = cleanText(item);
    if (!scheme || seen.has(scheme.toLowerCase())) continue;
    seen.add(scheme.toLowerCase());
    schemes.push(scheme);
  }
  return schemes;
}

const ROLE_CODE = /^[a-z]{3}$/;

/**
 * The contributor roles from a parsed file. A code must be three lowercase letters and be
 * unique, and a label must be text. Authors ("aut") are always present and come first.
 */
function readRoles(raw: unknown): RoleEntry[] {
  if (!Array.isArray(raw)) return DEFAULT_ROLES.map((r) => ({ ...r }));
  const seen = new Set<string>();
  const roles: RoleEntry[] = [];
  for (const item of raw) {
    if (typeof item !== "object" || item === null) continue;
    const code = typeof (item as Record<string, unknown>).code === "string" ? ((item as Record<string, unknown>).code as string).trim() : "";
    const label = cleanText((item as Record<string, unknown>).label);
    if (!ROLE_CODE.test(code) || !label || seen.has(code)) continue;
    seen.add(code);
    roles.push({ code, label });
  }
  const author = roles.findIndex((r) => r.code === "aut");
  if (author < 0) roles.unshift({ code: "aut", label: "Author" });
  else if (author > 0) roles.unshift(...roles.splice(author, 1));
  return roles;
}

/** A language tag such as "en" or "en-GB". */
const LANGUAGE_TAG = /^[A-Za-z]{2,3}(-[A-Za-z0-9]{1,8})*$/;

/** Script settings from a file: the Chrome permission is a true/false, the path is text. */
function readScripts(raw: unknown): ScriptSettings {
  const out: ScriptSettings = { ...DEFAULT_SCRIPTS };
  if (typeof raw !== "object" || raw === null) return out;
  const r = raw as Record<string, unknown>;
  if (typeof r.allowChrome === "boolean") out.allowChrome = r.allowChrome;
  if (typeof r.chromePath === "string") out.chromePath = r.chromePath.trim();
  return out;
}

function readNewBook(raw: unknown): NewBookDefaults {
  const out: NewBookDefaults = { ...DEFAULT_NEW_BOOK };
  if (typeof raw !== "object" || raw === null) return out;
  const r = raw as Record<string, unknown>;
  const language = cleanText(r.language);
  if (language && LANGUAGE_TAG.test(language)) out.language = language;
  if (typeof r.rights === "string") out.rights = r.rights.trim();
  return out;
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
  blankLineBetweenParagraphs: "boolean",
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
  return {
    version: 1,
    format,
    overrides,
    subjects: readSubjects(root.subjects),
    subjectSchemes: readSchemes(root.subjectSchemes),
    roles: readRoles(root.roles),
    newBook: readNewBook(root.newBook),
    scripts: readScripts(root.scripts),
  };
}

/**
 * The settings as written to settings.json. A subject with no scheme is written as its plain
 * heading, so a file that people edit by hand stays short.
 */
export function toJson(s: Settings): Record<string, unknown> {
  return {
    ...s,
    subjects: s.subjects.map((subject) => (subject.authority || subject.term ? subject : subject.label)),
  };
}
