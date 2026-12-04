// Which match the Find panel shows, and how the results change under it. Pure, so it can be tested
// without Svelte or the app.
import type { Match } from "./search";

export interface FileMatches {
  name: string;
  matches: Match[];
}

/** The match shown in the panel: its file, and where it starts in that file. */
export interface Selection {
  name: string;
  from: number;
}

/**
 * The selection to use after the results changed. The current match is kept while it is still there.
 * Otherwise the next match in the same file (at or after its place) is used, then the first match of
 * the first file. With no results there is no selection.
 */
export function nextSelection(results: FileMatches[], current: Selection | null): Selection | null {
  const first = results.find((file) => file.matches.length > 0);
  if (!first) return null;
  if (current) {
    const file = results.find((f) => f.name === current.name);
    if (file) {
      const exact = file.matches.find((m) => m.from === current.from);
      if (exact) return { name: file.name, from: exact.from };
      const later = file.matches.find((m) => m.from >= current.from);
      if (later) return { name: file.name, from: later.from };
    }
  }
  return { name: first.name, from: first.matches[0].from };
}

/**
 * The results with one file's matches replaced. A file with no matches is dropped. A file that is new
 * to the results is placed in book order (`order` is the book's entry names).
 */
export function withFileMatches(
  results: FileMatches[],
  name: string,
  matches: Match[],
  order: string[],
): FileMatches[] {
  const others = results.filter((file) => file.name !== name);
  if (matches.length === 0) return others;
  const rank = (fileName: string) => {
    const at = order.indexOf(fileName);
    return at < 0 ? order.length : at;
  };
  return [...others, { name, matches }].sort((a, b) => rank(a.name) - rank(b.name));
}
