import { SvelteSet } from "svelte/reactivity";
import type { EditorState } from "@codemirror/state";
import { api, runSave, type BookInfo, type EntryInfo, type Kind } from "./api";
import { notify } from "./notify.svelte";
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

  /** True while a background save runs; opening or creating a book waits for it. */
  saving = $state(false);
  private saveDone: Promise<void> | null = null;

  async open(path: string): Promise<void> {
    if (this.blockedBySave()) return;
    const book = await api.openEpub(path);
    this.adopt(book);
    notify.success(`Opened ${baseName(book.path)}`);
  }

  /**
   * Opens any supported file, chosen by its extension: an EPUB replaces the open book
   * (after asking about unsaved edits); audio goes to the player and leaves the book alone.
   */
  async openAny(path: string): Promise<void> {
    if (this.blockedBySave()) return;
    if (isMediaPath(path)) {
      // Standalone audio or video becomes an item in the Reader; the open book is left alone.
      const info = await media.openFile(path);
      reader.addStandalone(path, info.title, this.book?.spine.length ?? 0);
      ui.setView("reader");
      notify.success(`Opened ${info.title}`);
      return;
    }
    if (!isEpubPath(path)) {
      throw new Error(`Unsupported file type: ${baseName(path)}`);
    }
    if (!(await this.confirmDiscard())) return;
    await this.open(path);
  }

  /** Asks for a location, then creates a new book there and opens it. */
  /** Refuses to replace the open book while a save runs. Shows a warning when it does. */
  private blockedBySave(): boolean {
    if (!this.saving) return false;
    notify.warning("Wait for the save to finish before opening another file.");
    return true;
  }

  async createNew(): Promise<void> {
    if (this.blockedBySave()) return;
    if (!(await this.confirmDiscard())) return;
    const { save } = await import("@tauri-apps/plugin-dialog");
    const dest = await save({ filters: [EPUB_FILTER], defaultPath: "Untitled.epub" });
    if (!dest) return;
    const book = await api.createEpub(dest);
    this.adopt(book);
    notify.success(`Created ${baseName(book.path)}`);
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

  /** A text range the editor should select and scroll to (set by the Find tab). */
  reveal = $state<{ name: string; from: number; to: number } | null>(null);

  /** Opens the file in the Files tab with the given range selected. */
  revealMatch(name: string, from: number, to: number): void {
    ui.setView("files");
    this.openFile(name);
    this.reveal = { name, from, to };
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

  /**
   * Saves on a background thread (in Rust). A progress toast shows the work and offers
   * Cancel; the window stays usable meanwhile. The outcome is reported as a toast.
   */
  private async commit(dest: string | null): Promise<void> {
    if (!this.book) return;
    if (this.saving) {
      notify.info("A save is already in progress.");
      return;
    }

    // Snapshot the states being saved so edits made during the save are not lost.
    const snapshot = new Map(this.states);
    const changes = Store.toChanges(snapshot);
    const name = baseName(dest ?? this.book.path);
    const progress = notify.progress(`Saving ${name}…`, {
      actions: [{ label: "Cancel", run: () => void api.cancelSave() }],
    });

    let finish: () => void = () => {};
    this.saveDone = new Promise<void>((resolve) => (finish = resolve));
    this.saving = true;
    try {
      const outcome = await runSave(dest, changes, (p) => {
        const fraction = p.total > 0 ? p.done / p.total : 0;
        progress.update(fraction, `Saving ${name}… ${Math.floor(fraction * 100)}%`);
      });

      if (outcome.status === "ok" && outcome.book) {
        this.book = outcome.book;
        for (const [n, saved] of snapshot) {
          if (this.states.get(n) === saved) {
            this.dirty.delete(n);
            this.states.delete(n);
          }
        }
        this.revision++;
        progress.succeed(dest ? `Saved as ${baseName(dest)}` : `Saved ${name}`);
      } else if (outcome.status === "cancelled") {
        progress.close();
        notify.info("Save cancelled. The file was not changed.");
      } else {
        progress.fail(`Save failed: ${outcome.message ?? "unknown error"}`);
      }
    } catch (e) {
      progress.fail(`Save failed: ${e}`);
    } finally {
      this.saving = false;
      this.saveDone = null;
      finish();
    }
  }

  /** Resolves once any running save has finished (used before quitting). */
  async idle(): Promise<void> {
    await this.saveDone;
  }
}

export const store = new Store();
