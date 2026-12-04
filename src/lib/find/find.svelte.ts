import { notify } from "../notify.svelte";
import { runner } from "../scripts/runner.svelte";
import { store } from "../state.svelte";
import { isEditable, isReadOnly } from "../util";
import {
  buildPattern,
  findMatches,
  replaceAll,
  replaceOne,
  type Match,
  type SearchOptions,
} from "./search";
import { nextSelection, withFileMatches, type Selection } from "./selection";

/** Matches shown in total. Past this the search stops and says so. */
export const MAX_MATCHES = 5000;

export interface FileResult {
  name: string;
  matches: Match[];
}

/**
 * Find & Replace across the whole book. Searches the text each file currently has, so unsaved
 * edits are included. Replacements are ordinary edits (dirty files), like script results.
 */
class FindStore {
  query = $state("");
  replacement = $state("");
  regex = $state(false);
  matchCase = $state(false);
  wholeWord = $state(false);

  results = $state<FileResult[]>([]);
  /** True when the search hit MAX_MATCHES and stopped early. */
  truncated = $state(false);
  running = $state(false);
  /** A problem with the query (for example an invalid regex); null when fine. */
  error = $state<string | null>(null);

  /** Changes each time the Find field should take focus (Ctrl+Shift+F). */
  focusCount = $state(0);

  /** The match the panel shows, or null when there is none. */
  selected = $state<Selection | null>(null);
  /** Changes when the panel should jump to the selection (a search, a pick, a replace), not when text is typed. */
  jumps = $state(0);

  requestFocus(): void {
    this.focusCount++;
  }

  /** Book revision the results were made from. */
  private searchedRevision = $state<number | null>(null);
  /** Set when a match turned out to be gone; the results need a new search. */
  private forceStale = $state(false);
  private token = 0;

  get total(): number {
    return this.results.reduce((sum, file) => sum + file.matches.length, 0);
  }

  /** True when the book changed (or a match went missing) since the last search. */
  get stale(): boolean {
    if (this.forceStale) return true;
    return this.searchedRevision !== null && this.searchedRevision !== store.revision;
  }

  get hasSearched(): boolean {
    return this.searchedRevision !== null;
  }

  private options(): SearchOptions {
    return {
      query: this.query,
      regex: this.regex,
      matchCase: this.matchCase,
      wholeWord: this.wholeWord,
    };
  }

  private pattern(): RegExp | null {
    const built = buildPattern(this.options());
    if (built.ok) {
      this.error = null;
      return built.pattern;
    }
    this.error = built.error;
    return null;
  }

  /** Searches every editable text file in the book. Starting a new search cancels the old one. */
  async search(): Promise<void> {
    const token = ++this.token;
    this.results = [];
    this.truncated = false;
    this.forceStale = false;
    this.searchedRevision = store.revision;
    this.selected = null;

    if (this.query === "") {
      this.error = null;
      this.running = false;
      return;
    }
    const pattern = this.pattern();
    const book = store.book;
    if (!pattern || !book) {
      this.running = false;
      return;
    }

    this.running = true;
    const found: FileResult[] = [];
    let budget = MAX_MATCHES;
    try {
      for (const entry of store.entries) {
        if (token !== this.token) return;
        if (!isEditable(entry.kind) || isReadOnly(entry.name)) continue;

        const text = await store.currentText(entry.name);
        if (token !== this.token) return;

        const { matches, truncated } = findMatches(text, pattern, budget);
        if (matches.length > 0) {
          found.push({ name: entry.name, matches });
          this.results = [...found];
          budget -= matches.length;
        }
        if (truncated || budget <= 0) {
          this.truncated = true;
          break;
        }
        // Let the window repaint between files.
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
    } catch (error) {
      if (token === this.token) this.error = String(error);
    } finally {
      if (token === this.token) {
        this.running = false;
        this.selected = nextSelection(this.results, null);
        this.jumps++;
      }
    }
  }

  /** Blocks replacing while a script or save is using the book. Shows why. */
  private canWrite(): boolean {
    if (!store.book) return false;
    if (runner.running) {
      notify.warning("Wait for the script to finish before replacing text.");
      return false;
    }
    if (store.saving) {
      notify.warning("Wait for the save to finish before replacing text.");
      return false;
    }
    return true;
  }

  /** Replaces one match. Only that match changes; the file's other matches stay listed. */
  async replaceMatch(name: string, match: Match): Promise<void> {
    const pattern = this.pattern();
    if (!pattern || !this.canWrite()) return;
    const text = await store.currentText(name);
    const result = replaceOne(text, pattern, match.from, this.replacement, this.regex);
    if (!result.replaced) {
      notify.warning("That match is no longer there. Search again.");
      this.markStale();
      return;
    }
    await store.setText(name, result.text);
    this.refreshFile(name, pattern, result.text);
  }

  /** Replaces every match in one file. */
  async replaceInFile(name: string): Promise<void> {
    const pattern = this.pattern();
    if (!pattern || !this.canWrite()) return;
    const text = await store.currentText(name);
    const { text: next, count } = replaceAll(text, pattern, this.replacement, this.regex);
    if (count === 0) {
      notify.warning(`No matches left in ${name}. Search again.`);
      this.markStale();
      return;
    }
    await store.setText(name, next);
    this.refreshFile(name, pattern, next);
    notify.success(`Replaced ${count} in ${name}. Review them, then save.`);
  }

  /** Replaces every match in every file in the results. */
  async replaceAllFiles(): Promise<void> {
    const pattern = this.pattern();
    if (!pattern || !this.canWrite()) return;
    let total = 0;
    let files = 0;
    for (const file of this.results.map((f) => f.name)) {
      const text = await store.currentText(file);
      const { text: next, count } = replaceAll(text, pattern, this.replacement, this.regex);
      if (count === 0) continue;
      await store.setText(file, next);
      total += count;
      files++;
    }
    this.results = [];
    this.truncated = false;
    this.forceStale = false;
    this.searchedRevision = store.revision;
    this.selected = null;
    if (total === 0) {
      notify.warning("No matches left. Search again.");
    } else {
      const matches = total === 1 ? "match" : "matches";
      const fileWord = files === 1 ? "file" : "files";
      notify.success(`Replaced ${total} ${matches} in ${files} ${fileWord}. Review them, then save.`);
    }
  }

  /** Shows a match in the panel, selected. */
  select(name: string, match: Match): void {
    this.selected = { name, from: match.from };
    this.jumps++;
  }

  /** The panel's match: its file, its place in that file, and the match itself. */
  get selectedMatch(): { file: FileResult; index: number; match: Match } | null {
    const sel = this.selected;
    if (!sel) return null;
    const file = this.results.find((f) => f.name === sel.name);
    if (!file) return null;
    const index = file.matches.findIndex((m) => m.from === sel.from);
    if (index < 0) return null;
    return { file, index, match: file.matches[index] };
  }

  /**
   * The panel edited a file. Its matches are recomputed from its text now, so the list stays right
   * while typing. This does not mark the search stale: the edit was made by the search's own panel.
   */
  async fileEdited(name: string): Promise<void> {
    if (!this.hasSearched) return;
    const pattern = this.pattern();
    if (!pattern || !store.book) return;
    const text = await store.currentText(name);
    const { matches } = findMatches(text, pattern, MAX_MATCHES);
    this.results = withFileMatches(
      this.results,
      name,
      matches,
      store.entries.map((entry) => entry.name),
    );
    this.selected = nextSelection(this.results, this.selected);
    this.searchedRevision = store.revision;
    this.forceStale = false;
  }

  /** Opens a match in the editor with its text selected. */
  reveal(name: string, match: Match): void {
    store.revealMatch(name, match.from, match.to);
  }

  /** Recomputes one file's matches after it changed, so the list keeps matching the text. */
  private refreshFile(name: string, pattern: RegExp, text: string): void {
    const { matches } = findMatches(text, pattern, MAX_MATCHES);
    this.results = this.results
      .map((file) => (file.name === name ? { name, matches } : file))
      .filter((file) => file.matches.length > 0);
    this.selected = nextSelection(this.results, this.selected);
    this.jumps++;
    this.searchedRevision = store.revision;
    this.forceStale = false;
  }

  private markStale(): void {
    this.forceStale = true;
  }
}

export const find = new FindStore();
