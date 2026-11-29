// Pure search and replace helpers for Find & Replace. No app imports, so Node can test this file.

export interface SearchOptions {
  query: string;
  /** Treat the query as a regular expression; replacements may then use $1, $&, $<name>, ... */
  regex: boolean;
  matchCase: boolean;
  wholeWord: boolean;
}

export type PatternResult = { ok: true; pattern: RegExp } | { ok: false; error: string };

export interface Match {
  from: number;
  to: number;
  /** 1-based line number. */
  line: number;
  /** Text on the same line before the match (shortened, with "…" when cut). */
  before: string;
  hit: string;
  /** Text on the same line after the match (shortened, with "…" when cut). */
  after: string;
}

export interface FindResult {
  matches: Match[];
  truncated: boolean;
}

/** Characters of context shown on each side of a match. */
export const CONTEXT = 40;

/** Letters, digits and underscore: what counts as part of a word for whole-word matching. */
const WORD = "\\p{L}\\p{N}_";

export function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** Builds the search pattern, or explains why the query is not usable. */
export function buildPattern(options: SearchOptions): PatternResult {
  if (options.query === "") return { ok: false, error: "Enter text to find." };
  let source = options.regex ? options.query : escapeRegExp(options.query);
  if (options.wholeWord) source = `(?<![${WORD}])(?:${source})(?![${WORD}])`;
  const flags = "gmu" + (options.matchCase ? "" : "i");
  try {
    return { ok: true, pattern: new RegExp(source, flags) };
  } catch (error) {
    return { ok: false, error: error instanceof Error ? error.message : String(error) };
  }
}

/**
 * Every non-empty match in `text`, in order, with its line and nearby text. Empty matches
 * (such as from `a*`) are skipped so the search always moves forward. Stops at `limit`.
 */
export function findMatches(text: string, pattern: RegExp, limit = Infinity): FindResult {
  const matches: Match[] = [];
  let truncated = false;
  let line = 1;
  let counted = 0;

  for (const m of text.matchAll(new RegExp(pattern.source, pattern.flags))) {
    if (m[0].length === 0) continue;
    if (matches.length >= limit) {
      truncated = true;
      break;
    }
    const from = m.index ?? 0;
    const to = from + m[0].length;

    // Lines are counted incrementally, so a file with many matches is only scanned once.
    for (let i = counted; i < from; i++) if (text.charCodeAt(i) === 10) line++;
    counted = from;

    const lineStart = text.lastIndexOf("\n", from - 1) + 1;
    const lineEndAt = text.indexOf("\n", to);
    const lineEnd = lineEndAt === -1 ? text.length : lineEndAt;

    const beforeStart = Math.max(lineStart, from - CONTEXT);
    const afterEnd = Math.min(lineEnd, to + CONTEXT);
    matches.push({
      from,
      to,
      line,
      before: (beforeStart > lineStart ? "…" : "") + text.slice(beforeStart, from),
      hit: m[0],
      after: text.slice(to, afterEnd) + (afterEnd < lineEnd ? "…" : ""),
    });
  }
  return { matches, truncated };
}

/**
 * The replacement text for one match. In regex mode the JavaScript rules apply ($$, $&,
 * $`, $', $1..$99, $<name>). In plain mode the replacement is taken literally.
 */
export function expandReplacement(
  match: RegExpMatchArray,
  text: string,
  replacement: string,
  regex: boolean,
): string {
  if (!regex) return replacement;
  const groups = match.length - 1;
  return replacement.replace(/\$(\$|&|`|'|<[^>]*>|\d\d|\d)/g, (token, key: string) => {
    if (key === "$") return "$";
    if (key === "&") return match[0];
    if (key === "`") return text.slice(0, match.index ?? 0);
    if (key === "'") return text.slice((match.index ?? 0) + match[0].length);
    if (key.startsWith("<")) {
      if (!match.groups) return token;
      return match.groups[key.slice(1, -1)] ?? "";
    }
    const twoDigits = Number(key);
    if (key.length === 2 && twoDigits >= 1 && twoDigits <= groups) return match[twoDigits] ?? "";
    // "$12" with only one group means group 1 followed by "2", as JavaScript does.
    const oneDigit = Number(key[0]);
    if (oneDigit >= 1 && oneDigit <= groups) return (match[oneDigit] ?? "") + key.slice(1);
    return token;
  });
}

/** Replaces the match that starts at `from` (as found by findMatches). Returns the text and whether it changed. */
export function replaceOne(
  text: string,
  pattern: RegExp,
  from: number,
  replacement: string,
  regex: boolean,
): { text: string; replaced: boolean } {
  for (const m of text.matchAll(new RegExp(pattern.source, pattern.flags))) {
    if (m[0].length === 0 || m.index !== from) continue;
    const to = from + m[0].length;
    return {
      text: text.slice(0, from) + expandReplacement(m, text, replacement, regex) + text.slice(to),
      replaced: true,
    };
  }
  return { text, replaced: false };
}

/** Replaces every non-empty match in `text`. Returns the new text and how many were replaced. */
export function replaceAll(
  text: string,
  pattern: RegExp,
  replacement: string,
  regex: boolean,
): { text: string; count: number } {
  let out = "";
  let last = 0;
  let count = 0;
  for (const m of text.matchAll(new RegExp(pattern.source, pattern.flags))) {
    if (m[0].length === 0) continue;
    const from = m.index ?? 0;
    out += text.slice(last, from) + expandReplacement(m, text, replacement, regex);
    last = from + m[0].length;
    count++;
  }
  if (count === 0) return { text, count: 0 };
  return { text: out + text.slice(last), count };
}
