import { SvelteSet } from "svelte/reactivity";
import type { EditorState } from "@codemirror/state";
import { api, type BookInfo, type EntryInfo, type Kind } from "./api";
import { baseName, isEpubPath, isMediaPath, isReadOnly } from "./util";
import { media } from "./media.svelte";
import { ui } from "./ui.svelte";
import { reader } from "./reader.svelte";

const DIALOG_TITLE = "SpineWriter";
const EPUB_FILTER = { name: "EPUB", extensions: ["epub"] };

class Store {
  book = $state<BookInfo | null>(null);
  /** Open tabs, as entry names, in tab order. */
  tabs = $state<string[]>([]);
  active = $state<string | null>(null);
  /** Last error to show in the status bar; null when there is none. */
  error = $state<string | null>(null);
  /** Bumps on any text or book change; views use it to refresh derived data. */
  revision = $state(0);
  /** Bumps only when text is changed from outside the editor (e.g. the Metadata tab). */
  externalVersion = $state(0);

  readonly dirty = new SvelteSet<string>();

  /**
   * Editor states for dirty files only. Clean files are not kept in memory:
   * they are re-read from the archive when shown again.
   */
  private states = new Map<string, EditorState>();

  get hasDirty(): boolean {
    return this.dirty.size > 0;
  }

  get activeEntry(): EntryInfo | undefined {
    return this.book?.entries.find((e) => e.name === this.active);
  }

  get title(): string {
    return this.book ? baseName(this.book.path) : "";
  }

  kindOf(name: string): Kind {
    return this.book?.entries.find((e) => e.name === name)?.kind ?? "other";
  }

  /** Asks before throwing away unsaved edits. Resolves true when it is safe to continue. */
  async confirmDiscard(message = "You have unsaved changes. Discard them?"): Promise<boolean> {
    if (!this.hasDirty) return true;
    const { ask } = await import("@tauri-apps/plugin-dialog");
    return ask(message, { title: DIALOG_TITLE, kind: "warning" });
  }

  async open(path: string): Promise<void> {
    this.adopt(await api.openEpub(path));
  }

  /**
   * Opens any supported file, chosen by its extension: an EPUB replaces the open book
   * (after asking about unsaved edits); audio goes to the player and leaves the book alone.
   */
  async openAny(path: string): Promise<void> {
    if (isMediaPath(path)) {
      // Standalone audio becomes an item in the Reader; the open book is left alone.
      const info = await media.openFile(path);
      reader.addStandalone(path, info.title, this.book?.spine.length ?? 0);
      ui.setView("reader");
      return;
    }
    if (!isEpubPath(path)) {
      throw new Error(`Unsupported file type: ${baseName(path)}`);
    }
    if (!(await this.confirmDiscard())) return;
    await this.open(path);
  }

  /** Asks for a location, then creates a new book there and opens it. */
  async createNew(): Promise<void> {
    if (!(await this.confirmDiscard())) return;
    const { save } = await import("@tauri-apps/plugin-dialog");
    const dest = await save({ filters: [EPUB_FILTER], defaultPath: "Untitled.epub" });
    if (!dest) return;
    this.adopt(await api.createEpub(dest));
  }

  private adopt(book: BookInfo): void {
    // Audio that belonged to the previous book would point at the wrong book.
    media.unloadFromBook();
    reader.resetSelection();
    this.book = book;
    this.tabs = [];
    this.active = null;
    this.dirty.clear();
    this.states.clear();
    this.revision++;
    const first = book.spine[0];
    if (first) this.openFile(first);
  }

  openFile(name: string): void {
    if (!this.tabs.includes(name)) this.tabs = [...this.tabs, name];
    this.active = name;
  }

  activate(name: string): void {
    this.active = name;
  }

  async closeTab(name: string): Promise<void> {
    if (this.dirty.has(name)) {
      const { ask } = await import("@tauri-apps/plugin-dialog");
      const discard = await ask(`"${baseName(name)}" has unsaved changes. Close and discard them?`, {
        title: DIALOG_TITLE,
        kind: "warning",
      });
      if (!discard) return;
      this.dirty.delete(name);
      this.states.delete(name);
    }
    const index = this.tabs.indexOf(name);
    this.tabs = this.tabs.filter((t) => t !== name);
    if (this.active === name) {
      this.active = this.tabs[Math.min(index, this.tabs.length - 1)] ?? null;
    }
  }

  /**
   * Returns the editor state for a text file: the kept state if the file is dirty,
   * otherwise a fresh one built from the archive.
   */
  async loadState(name: string): Promise<EditorState> {
    const kept = this.states.get(name);
    if (kept) return kept;
    const [cm, text] = await Promise.all([import("./cm"), api.readText(name)]);
    return cm.makeState(this.kindOf(name), text, (state) => this.edited(name, state), isReadOnly(name));
  }

  private edited(name: string, state: EditorState): void {
    this.states.set(name, state);
    this.dirty.add(name);
    this.revision++;
  }

  /** Unsaved text of every dirty file, keyed by entry name. */
  pendingChanges(): Record<string, string> {
    return Store.toChanges(this.states);
  }

  /** Current text of a file: unsaved text if it is dirty, otherwise what is on disk. */
  async currentText(name: string): Promise<string> {
    const state = this.states.get(name);
    return state ? state.doc.toString() : api.readText(name);
  }

  /**
   * Replaces a file's whole text as an ordinary edit: it becomes dirty, and an
   * open editor for it shows the new text.
   */
  async setText(name: string, text: string): Promise<void> {
    const base = this.states.get(name) ?? (await this.loadState(name));
    if (base.doc.toString() === text) return;
    const next = base.update({
      changes: { from: 0, to: base.doc.length, insert: text },
    }).state;
    this.edited(name, next);
    this.externalVersion++;
  }

  private static toChanges(states: Map<string, EditorState>): Record<string, string> {
    const changes: Record<string, string> = {};
    for (const [name, state] of states) {
      changes[name] = state.doc.toString();
    }
    return changes;
  }

  async save(): Promise<void> {
    if (!this.book) return;
    await this.commit(null);
  }

  async saveAs(): Promise<void> {
    if (!this.book) return;
    const { save } = await import("@tauri-apps/plugin-dialog");
    const dest = await save({ filters: [EPUB_FILTER], defaultPath: this.title || "book.epub" });
    if (!dest) return;
    await this.commit(dest);
  }

  private async commit(dest: string | null): Promise<void> {
    // Snapshot the states being saved so edits made during the save are not lost.
    const snapshot = new Map(this.states);
    const changes = Store.toChanges(snapshot);

    this.book = await api.saveEpub(dest, changes);

    for (const [name, saved] of snapshot) {
      if (this.states.get(name) === saved) {
        this.dirty.delete(name);
        this.states.delete(name);
      }
    }
    this.revision++;
  }
}

export const store = new Store();
