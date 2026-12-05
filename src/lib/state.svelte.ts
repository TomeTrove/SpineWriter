import { SvelteSet } from "svelte/reactivity";
import type { EditorState } from "@codemirror/state";
import { api, runSave, type BookInfo, type EntryInfo, type Kind, type LayoutEntry } from "./api";
import { notify } from "./notify.svelte";
import { baseName, isConvertiblePath, isEditable, isEpubPath, isMediaPath, isReadOnly } from "./util";
import { media } from "./media.svelte";
import { ui } from "./ui.svelte";
import { settings } from "./settings.svelte";
import { reader } from "./reader.svelte";
import { addItem, addItemAfter, manifestIds, removeItem, setCover, spinePaths } from "./files/opf";
import { hasReferences, referencesTo, rewriteRefs } from "./files/refs";
import {
  dirOf,
  folderMoves,
  freeCopyName,
  isChapterPath,
  isInside,
  joinPath,
  kindFor,
  manifestId,
  mediaTypeFor,
  relativeHref,
  validatePath,
} from "./files/paths";
import { externalName, externalPath, folderChoices, folderOptions, isExternalName } from "./files/external";
import { dialogs } from "./dialogs.svelte";
import { chapterTemplate } from "./files/templates";

const DIALOG_TITLE = "SpineWriter";
const EPUB_FILTER = { name: "EPUB", extensions: ["epub"] };
/** Files the structure tools never move, delete or replace. */
const PROTECTED_NAMES = new Set(["mimetype", "META-INF/container.xml"]);

/**
 * Where the bytes of a file in the working book come from. Archive files are copied from the
 * saved book on save; text is held in the editor; disk files are copied in from disk on save.
 */
export type Origin =
  | { kind: "archive"; name: string }
  | { kind: "text"; spine: boolean }
  | { kind: "disk"; path: string };

/** What Copy in the Files tab holds: the items copied, and the system's file list when it was copied. */
export interface TreeClipboard {
  items: { kind: "file" | "folder"; path: string }[];
  osFiles: string[];
}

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
   * Text files outside the book opened as tabs (named by `externalName`). Kept apart from the
   * book: they are never part of its layout, save or overlay, and they do not bump `revision`.
   */
  private extStates = new Map<string, EditorState>();
  /** Each external file's line endings and byte order mark, restored when it is saved. */
  private extInfo = new Map<string, { crlf: boolean; bom: boolean }>();
  readonly externalDirty = new SvelteSet<string>();

  /** Whether a tab has unsaved edits, in the book or outside it. */
  isDirty(name: string): boolean {
    return this.dirty.has(name) || this.externalDirty.has(name);
  }

  /** Whether anything at all is unsaved: the book, or an external file. Used for the window and quit. */
  get anyDirty(): boolean {
    return this.hasDirty || this.externalDirty.size > 0;
  }

  /**
   * Editor states for dirty files only. Clean files are not kept in memory:
   * they are re-read from the archive when shown again.
   */
  private states = new Map<string, EditorState>();

  /**
   * Structural changes not yet saved: every file of the working book, keyed by its current
   * name. Null while the structure is the same as the saved book's.
   */
  files = $state<Record<string, Origin> | null>(null);
  /** Folders created with no file in them yet. Shown in the tree; cleared on save. */
  emptyFolders = $state<string[]>([]);
  /** What Copy last put on the tree's clipboard. Paste reads it; opening another book clears it. */
  treeClipboard = $state<TreeClipboard | null>(null);

  /** True when files were added, moved or deleted, or the book has unsaved text. */
  get hasDirty(): boolean {
    return this.dirty.size > 0 || this.files !== null || this.emptyFolders.length > 0 || this.unsavedCopy;
  }

  /** True while the open book is a copy made from another file and has not been saved anywhere yet. */
  unsavedCopy = $state(false);

  /** The book's entries as they are now, with pending moves, deletions and additions applied. */
  get entries(): EntryInfo[] {
    if (!this.book) return [];
    if (this.files === null) return this.book.entries;
    const sizes = new Map(this.book.entries.map((e) => [e.name, e.size]));
    return Object.entries(this.files).map(([name, origin]) => ({
      name,
      size: origin.kind === "archive" ? (sizes.get(origin.name) ?? 0) : 0,
      kind: kindFor(name),
    }));
  }

  /**
   * Reading order from the package file's unsaved text, or null when that text is saved.
   * Reading it from the OPF means spine edits (and the chapter adds and removes that go
   * through the OPF) show up at once.
   */
  private opfSpine = $state<string[] | null>(null);

  /** Reading order as it is now: the OPF's spine when it has unsaved edits, else the saved book's. */
  get spineNow(): string[] {
    if (!this.book) return [];
    if (this.opfSpine !== null) {
      const names = new Set(this.entries.map((e) => e.name));
      return this.opfSpine.filter((name) => names.has(name));
    }
    if (this.files === null) return this.book.spine;
    const currentFor = new Map<string, string>();
    for (const [name, origin] of Object.entries(this.files)) {
      if (origin.kind === "archive") currentFor.set(origin.name, name);
    }
    const kept = this.book.spine.map((archive) => currentFor.get(archive)).filter((n): n is string => !!n);
    const added = Object.entries(this.files)
      .filter(([, origin]) => origin.kind === "text" && origin.spine)
      .map(([name]) => name);
    return [...kept, ...added];
  }

  /** Name of the file inside the saved book, or null for a file that is not saved yet. */
  archiveName(name: string): string | null {
    if (!this.book) return null;
    if (this.files === null) return name;
    const origin = this.files[name];
    return origin?.kind === "archive" ? origin.name : null;
  }

  get activeEntry(): EntryInfo | undefined {
    return this.entries.find((e) => e.name === this.active);
  }

  get title(): string {
    return this.book ? baseName(this.book.path) : "";
  }

  kindOf(name: string): Kind {
    return kindFor(name);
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
      reader.addStandalone(path, info.title, this.spineNow.length);
      ui.setView("reader");
      notify.success(`Opened ${info.title}`);
      return;
    }
    if (isConvertiblePath(path)) {
      await this.openConverted(path);
      return;
    }
    if (!isEpubPath(path)) {
      // Any other file is opened as a text tab; it does not touch the open book.
      await this.openExternal(path);
      return;
    }
    if (!(await this.confirmDiscard())) return;
    await this.open(path);
  }

  /**
   * Opens a text file from outside the book as a tab in the Files editor. A clean tab for the same
   * file is re-read from disk; a tab with unsaved edits is just shown.
   */
  async openExternal(path: string): Promise<void> {
    const name = externalName(path);
    if (this.externalDirty.has(name) && this.extStates.has(name)) {
      this.openFile(name);
      ui.setView("files");
      return;
    }
    const opened = await api.openExternal(path);
    const cm = await import("./cm");
    const state = await cm.makeState(kindFor(path), opened.text, (s) => this.externalEdited(name, s), false);
    this.extStates.set(name, state);
    this.extInfo.set(name, { crlf: opened.crlf, bom: opened.bom });
    this.externalDirty.delete(name);
    this.openFile(name);
    ui.setView("files");
  }

  /** An edit to an external file: it becomes unsaved. The book is not affected. */
  private externalEdited(name: string, state: EditorState): void {
    this.extStates.set(name, state);
    this.externalDirty.add(name);
  }

  /** Saves an external file back to its place on disk. */
  private async saveExternal(name: string): Promise<void> {
    const state = this.extStates.get(name);
    const info = this.extInfo.get(name);
    if (!state || !info) return;
    const path = externalPath(name);
    const text = state.doc.toString();
    // The settings file must stay valid JSON, or the app would keep the last good settings.
    if (path === settings.path) {
      try {
        JSON.parse(text);
      } catch (e) {
        notify.warning(`Not saved: settings.json is not valid JSON (${(e as Error).message}).`);
        return;
      }
    }
    try {
      await api.writeExternal(path, text, info.crlf, info.bom);
    } catch (e) {
      notify.error(`Could not save ${baseName(path)}: ${e}`);
      return;
    }
    this.externalDirty.delete(name);
    if (path === settings.path) await settings.reload();
    notify.success(`Saved ${baseName(path)}`);
  }

  /** Removes an external tab and its state, without asking. */
  private dropExternal(name: string): void {
    this.extStates.delete(name);
    this.extInfo.delete(name);
    this.externalDirty.delete(name);
    this.closeTabs(new Set([name]));
  }

  /**
   * Adds an image a script made. Its bytes are kept by the app (at `stashedPath`) and copied into the
   * book on save. Its package entry was written by the script, so the manifest is not touched here.
   */
  addStashedFile(name: string, stashedPath: string): void {
    this.files = { ...this.ensureFiles(), [name]: { kind: "disk" as const, path: stashedPath } };
    this.revision++;
  }

  /** Asks which folder of the book to put an external file in (from the folders that exist), then adds it. */
  async addExternalWithPrompt(name: string): Promise<boolean> {
    if (!this.book || !this.extStates.has(name)) return false;
    const folders = folderChoices(this.entries.map((e) => e.name), this.emptyFolders);
    const folder = await dialogs.choose(
      "Add to book",
      `Choose the folder in the book for "${baseName(externalPath(name))}".`,
      folderOptions(folders),
      "",
      "Add",
    );
    if (folder === null) return false;
    return this.addExternalToBook(name, folder);
  }

  /**
   * Adds an external file to the book in `folder` and converts its tab to the book's file: the
   * current text goes into the book, and the disk file is left as it is.
   */
  async addExternalToBook(name: string, folder: string): Promise<boolean> {
    const state = this.extStates.get(name);
    if (!state || !this.book) return false;
    const path = joinPath(folder, baseName(externalPath(name)));
    const added = await this.createText(path, state.doc.toString(), isChapterPath(path));
    if (!added) return false;
    this.dropExternal(name);
    return true;
  }

  /** Refuses to replace the open book while a save runs. Shows a warning when it does. */
  private blockedBySave(): boolean {
    if (!this.saving) return false;
    notify.warning("Wait for the save to finish before opening another file.");
    return true;
  }

  /**
   * Opens a Word, OpenDocument, RTF or Kindle file as a new EPUB built from it. The copy is open
   * and unsaved: Save asks where to keep it. The original file is not changed.
   */
  async openConverted(path: string): Promise<void> {
    if (this.blockedBySave()) return;
    if (!(await this.confirmDiscard())) return;
    const opened = await api.openDocument(path);
    this.adopt(opened.book);
    this.unsavedCopy = true;
    const { summary } = opened;
    notify.success(
      `Opened ${baseName(path)} as a new EPUB: ${summary.chapters} chapter${summary.chapters === 1 ? "" : "s"}, ${summary.images} image${summary.images === 1 ? "" : "s"}. Save it to keep it.`,
    );
    if (summary.skipped.length > 0) {
      notify.warning(`Not carried over: ${summary.skipped.join(", ")}.`);
    }
  }

  async createNew(): Promise<void> {
    if (this.blockedBySave()) return;
    if (!(await this.confirmDiscard())) return;
    const { save } = await import("@tauri-apps/plugin-dialog");
    const dest = await save({ filters: [EPUB_FILTER], defaultPath: "Untitled.epub" });
    if (!dest) return;
    const { language, rights } = settings.current.newBook;
    const book = await api.createEpub(dest, language, rights);
    this.adopt(book);
    notify.success(`Created ${baseName(book.path)}`);
  }

  private adopt(book: BookInfo): void {
    // Audio that belonged to the previous book would point at the wrong book.
    media.unloadFromBook();
    reader.resetSelection();
    this.book = book;
    this.unsavedCopy = false;
    this.treeClipboard = null;
    // External tabs are not part of the book, so they stay open across books.
    this.tabs = this.tabs.filter(isExternalName);
    this.active = null;
    this.dirty.clear();
    this.states.clear();
    this.refreshSpine();
    this.files = null;
    this.emptyFolders = [];
    this.revision++;
    const first = book.spine[0];
    if (first) this.openFile(first);
  }

  openFile(name: string): void {
    if (!this.tabs.includes(name)) this.tabs = [...this.tabs, name];
    this.active = name;
  }

  /** Bumps each time the open file should be formatted (shortcut, tab-bar button or menu). */
  formatRequests = $state(0);

  requestFormat(): void {
    this.formatRequests++;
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
    if (isExternalName(name)) {
      if (this.externalDirty.has(name)) {
        const { ask } = await import("@tauri-apps/plugin-dialog");
        const discard = await ask(`"${baseName(externalPath(name))}" has unsaved changes. Close and discard them?`, {
          title: DIALOG_TITLE,
          kind: "warning",
        });
        if (!discard) return;
      }
      this.dropExternal(name);
      return;
    }
    if (this.dirty.has(name)) {
      // A new file has nothing on disk to go back to, so discarding its tab deletes it.
      if (this.files?.[name]?.kind === "text") {
        const { ask } = await import("@tauri-apps/plugin-dialog");
        const discard = await ask(`"${baseName(name)}" is new and unsaved. Close and delete it?`, {
          title: DIALOG_TITLE,
          kind: "warning",
        });
        if (!discard) return;
        await this.deleteFiles([name], { confirmed: true });
        return;
      }
      const { ask } = await import("@tauri-apps/plugin-dialog");
      const discard = await ask(`"${baseName(name)}" has unsaved changes. Close and discard them?`, {
        title: DIALOG_TITLE,
        kind: "warning",
      });
      if (!discard) return;
      this.dirty.delete(name);
      this.states.delete(name);
      this.refreshSpine();
    }
    this.closeTabs(new Set([name]));
  }

  /** Removes tabs for these names; the active tab moves to a neighbour when it was one of them. */
  private closeTabs(names: Set<string>): void {
    const index = this.tabs.findIndex((t) => names.has(t));
    if (index < 0) return;
    this.tabs = this.tabs.filter((t) => !names.has(t));
    if (this.active !== null && names.has(this.active)) {
      this.active = this.tabs[Math.min(index, this.tabs.length - 1)] ?? null;
    }
  }

  /**
   * Returns the editor state for a text file: the kept state if the file is dirty,
   * otherwise a fresh one built from the archive.
   */
  async loadState(name: string): Promise<EditorState> {
    if (isExternalName(name)) {
      const open = this.extStates.get(name);
      if (!open) throw new Error(`"${baseName(externalPath(name))}" is not open.`);
      return open;
    }
    const kept = this.states.get(name);
    if (kept) return kept;
    const [cm, text] = await Promise.all([import("./cm"), this.readArchive(name)]);
    return cm.makeState(kindFor(name), text, (state) => this.edited(name, state), isReadOnly(name));
  }

  private edited(name: string, state: EditorState): void {
    this.states.set(name, state);
    this.dirty.add(name);
    if (name === this.book?.opf_path) this.refreshSpine();
    this.revision++;
  }

  /** Re-reads the reading order from the unsaved package file, or clears it when the file is saved. */
  private refreshSpine(): void {
    const opf = this.book?.opf_path;
    const state = opf ? this.states.get(opf) : undefined;
    this.opfSpine = opf && state ? spinePaths(state.doc.toString(), opf) : null;
  }

  /** Text of a file as saved in the book. Throws for a file that has not been saved yet. */
  private async readArchive(name: string): Promise<string> {
    const archive = this.archiveName(name);
    if (archive === null) throw new Error(`"${baseName(name)}" has not been saved yet.`);
    return api.readText(archive);
  }

  /** Bytes of a file in the working book, by its current name (unsaved files included). */
  async readBytes(name: string): Promise<Uint8Array> {
    await this.syncWorking();
    return api.readBytes(name);
  }

  /** Unsaved text of every dirty file, keyed by entry name. */
  pendingChanges(): Record<string, string> {
    return Store.toChanges(this.states);
  }

  /** Where each file of the working book gets its bytes, or null while the structure is the saved one. */
  workingLayout(): LayoutEntry[] | null {
    if (this.files === null) return null;
    return this.buildLayout(this.states);
  }

  /** The revision last sent to Rust as the working book. */
  private syncedRevision = -1;
  /** Sends are chained so Rust receives them in order. */
  private syncQueue: Promise<void> = Promise.resolve();

  /**
   * Sends the working book (unsaved text and structure) to Rust, so the reader and the file
   * previews show what is being edited. Resolves once Rust has it. Sends only when something changed.
   */
  syncWorking(): Promise<void> {
    if (!this.book) return Promise.resolve();
    if (this.syncedRevision !== this.revision) {
      this.syncedRevision = this.revision;
      const changes = this.pendingChanges();
      const layout = this.workingLayout();
      const send = () => api.setOverlay(changes, layout);
      this.syncQueue = this.syncQueue.then(send, send);
    }
    return this.syncQueue;
  }

  /** Current text of a file: unsaved text if it is dirty, otherwise what is on disk. */
  async currentText(name: string): Promise<string> {
    if (isExternalName(name)) return this.extStates.get(name)?.doc.toString() ?? "";
    const state = this.states.get(name);
    return state ? state.doc.toString() : this.readArchive(name);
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

  // ------------------------------------------------------------ structure

  /** The current listing: the working structure if there is one, else the saved book's files. */
  private listing(): Record<string, Origin> {
    if (this.files !== null) return this.files;
    const origins: Record<string, Origin> = {};
    // mimetype is listed (read-only, protected) so it stays visible; the writer always puts it first.
    for (const entry of this.book?.entries ?? []) {
      origins[entry.name] = { kind: "archive", name: entry.name };
    }
    return origins;
  }

  /** Starts a working structure from the saved book, if there is not one yet. */
  private ensureFiles(): Record<string, Origin> {
    if (this.files === null) this.files = this.listing();
    return this.files;
  }

  /** Refuses structural changes while a save is writing the book. */
  private canChange(): boolean {
    if (!this.book) return false;
    if (this.saving) {
      notify.warning("Wait for the save to finish before changing files.");
      return false;
    }
    return true;
  }

  private fail(message: string): false {
    notify.warning(message);
    return false;
  }

  private isProtected(name: string): boolean {
    return PROTECTED_NAMES.has(name) || name === this.book?.opf_path;
  }

  /**
   * Moves or renames files. `moves` maps each current name to its new name. Links in the
   * book's text files are updated to match, and the package file lists the new paths.
   */
  async moveFiles(moves: Map<string, string>): Promise<boolean> {
    if (!this.canChange() || moves.size === 0) return false;
    const listing = this.listing();

    const targets = new Map<string, string>();
    for (const [from, rawTo] of moves) {
      if (!(from in listing)) return this.fail(`"${from}" is not in the book.`);
      if (this.isProtected(from)) return this.fail(`"${baseName(from)}" cannot be moved.`);
      const checked = validatePath(rawTo);
      if (!checked.ok) return this.fail(checked.error);
      if (targets.has(checked.path)) return this.fail(`Two files would be called "${checked.path}".`);
      if (checked.path in listing && !moves.has(checked.path)) {
        return this.fail(`"${checked.path}" already exists.`);
      }
      targets.set(checked.path, from);
    }
    // Map each source to its checked destination (validatePath may trim slashes).
    const mapping = new Map<string, string>();
    for (const [to, from] of targets) mapping.set(from, to);

    // Links are worked out against the current text, before anything is renamed.
    const mapTarget = (target: string) => mapping.get(target) ?? null;
    const updates: { name: string; text: string }[] = [];
    for (const name of Object.keys(listing)) {
      if (!hasReferences(name) || !isEditable(kindFor(name)) || isReadOnly(name)) continue;
      const newName = mapping.get(name) ?? name;
      const text = await this.currentText(name);
      const rewritten = rewriteRefs(text, { oldPath: name, newPath: newName }, mapTarget);
      if (rewritten !== text) updates.push({ name: newName, text: rewritten });
    }

    const next: Record<string, Origin> = {};
    for (const [name, origin] of Object.entries(listing)) next[mapping.get(name) ?? name] = origin;

    // Unsaved edits follow their file: the editor is rebuilt under the new name.
    const oldStates = new Map(this.states);
    this.states.clear();
    const cm = await import("./cm");
    for (const [name, state] of oldStates) {
      const to = mapping.get(name) ?? name;
      if (to === name) {
        this.states.set(name, state);
        continue;
      }
      const rebuilt = await cm.makeState(kindFor(to), state.doc.toString(), (s) => this.edited(to, s), isReadOnly(to));
      this.states.set(to, rebuilt);
    }
    const dirtyNow = [...this.dirty];
    this.dirty.clear();
    for (const name of dirtyNow) this.dirty.add(mapping.get(name) ?? name);
    this.tabs = [...new Set(this.tabs.map((t) => mapping.get(t) ?? t))];
    if (this.active !== null) this.active = mapping.get(this.active) ?? this.active;

    this.files = next;
    this.refreshSpine();
    for (const update of updates) await this.setText(update.name, update.text);
    this.revision++;
    return true;
  }

  /**
   * Renames or moves whole folders (`from` folder -> `to` folder). Every file inside moves with
   * its folder, through moveFiles, so links and the package file follow. Folders with no files
   * yet are renamed in the list of empty folders.
   */
  async moveFolders(moves: Map<string, string>): Promise<boolean> {
    if (!this.canChange() || moves.size === 0) return false;
    const listing = this.listing();
    const names = Object.keys(listing);

    const fileMoves = new Map<string, string>();
    const emptyNext: string[] = this.emptyFolders.slice();
    for (const [from, rawTo] of moves) {
      if (from === "") return this.fail("The top level cannot be moved.");
      const checked = validatePath(rawTo);
      if (!checked.ok) return this.fail(checked.error);
      const to = checked.path;
      if (to === from) continue;
      if (isInside(to, from)) return this.fail("A folder cannot be moved into itself.");
      for (const [name, target] of folderMoves(names, from, to)) fileMoves.set(name, target);
      const i = emptyNext.indexOf(from);
      if (i >= 0) emptyNext[i] = to;
    }

    if (fileMoves.size > 0) {
      // Files of a moved folder are renamed in one operation, so links are rewritten once.
      if (!(await this.moveFiles(fileMoves))) return false;
    }
    this.emptyFolders = emptyNext;
    return true;
  }

  private failNull(message: string): null {
    notify.warning(message);
    return null;
  }

  /** Whether a folder exists in the working book: it holds a file, or it is an empty folder. */
  folderExists(folder: string): boolean {
    return this.emptyFolders.includes(folder) || Object.keys(this.listing()).some((n) => n.startsWith(`${folder}/`));
  }

  /**
   * Copies files inside the book. `copies` maps each source to its new name, which is checked here.
   * A copy is an unsaved change like any other. Editable text is rewritten so its links follow the
   * copies, and a copy of a chapter goes into the reading order right after the original. Resolves
   * with the new names, or null when nothing was copied.
   */
  async copyFiles(copies: Map<string, string>): Promise<string[] | null> {
    if (!this.canChange() || copies.size === 0) return null;
    const listing = this.listing();
    const mapping = new Map<string, string>();
    const seen = new Set<string>();
    for (const [from, rawTo] of copies) {
      if (!(from in listing)) return this.failNull(`"${from}" is not in the book.`);
      if (this.isProtected(from)) return this.failNull(`"${baseName(from)}" cannot be copied.`);
      const checked = validatePath(rawTo);
      if (!checked.ok) return this.failNull(checked.error);
      if (checked.path in listing || seen.has(checked.path)) return this.failNull(`"${checked.path}" already exists.`);
      seen.add(checked.path);
      mapping.set(from, checked.path);
    }

    const opf = this.book!.opf_path;
    const cm = await import("./cm");
    const mapTarget = (target: string) => mapping.get(target) ?? null;
    const reading = new Set(this.spineNow);
    const next: Record<string, Origin> = { ...listing };
    const created: { from: string; to: string; spine: boolean }[] = [];
    const textCopies: { to: string; text: string }[] = [];
    for (const [from, to] of mapping) {
      const origin = listing[from];
      const state = this.states.get(from);
      const inSpine = reading.has(from);
      let copied: Origin = origin.kind === "text" ? { kind: "text", spine: inSpine } : { ...origin };
      if (isEditable(kindFor(from)) && (state !== undefined || hasReferences(from))) {
        const text = await this.currentText(from);
        const rewritten = hasReferences(from) ? rewriteRefs(text, { oldPath: from, newPath: to }, mapTarget) : text;
        if (state !== undefined || rewritten !== text) {
          copied = { kind: "text", spine: inSpine };
          textCopies.push({ to, text: rewritten });
        }
      }
      next[to] = copied;
      created.push({ from, to, spine: inSpine });
    }

    this.files = next;
    for (const { to, text } of textCopies) {
      this.edited(to, await cm.makeState(kindFor(to), text, (s) => this.edited(to, s), isReadOnly(to)));
    }
    let opfText = await this.currentText(opf);
    const ids = manifestIds(opfText);
    for (const { from, to, spine } of created) {
      const id = manifestId(to, ids);
      ids.add(id);
      opfText = addItemAfter(opfText, opf, { id, path: to, mediaType: mediaTypeFor(to) }, { spine, afterPath: spine ? from : null });
    }
    await this.setText(opf, opfText);
    this.revision++;
    return created.map((c) => c.to);
  }

  /**
   * Copies folders with everything in them. `copies` maps each source folder to its new folder. Files
   * are copied as in copyFiles; empty folders are copied as empty folders. Resolves with the new file
   * names, or null when nothing was copied.
   */
  async copyFolders(copies: Map<string, string>): Promise<string[] | null> {
    if (!this.canChange() || copies.size === 0) return null;
    const names = Object.keys(this.listing());
    const fileCopies = new Map<string, string>();
    const emptyCopies: string[] = [];
    for (const [from, rawTo] of copies) {
      if (from === "") return this.failNull("The top level cannot be copied.");
      const checked = validatePath(rawTo);
      if (!checked.ok) return this.failNull(checked.error);
      const to = checked.path;
      if (isInside(to, from)) return this.failNull("A folder cannot be copied into itself.");
      for (const [name, target] of folderMoves(names, from, to)) fileCopies.set(name, target);
      for (const empty of this.emptyFolders) {
        if (!isInside(empty, from)) continue;
        const rest = empty.slice(from.length).replace(/^\//, "");
        emptyCopies.push(rest ? joinPath(to, rest) : to);
      }
    }
    const created = fileCopies.size > 0 ? await this.copyFiles(fileCopies) : [];
    if (created === null) return null;
    if (emptyCopies.length > 0) this.emptyFolders = [...this.emptyFolders, ...emptyCopies];
    return created;
  }

  /**
   * Adds files that were copied in the system's file manager. `files` pairs each file's place on disk
   * with its path inside `folder` (folders keep their structure). A name already taken becomes a copy
   * name instead of failing. Resolves with the new names, or null when nothing was added.
   */
  async pasteFromDisk(files: { disk: string; rel: string }[], folder: string): Promise<string[] | null> {
    if (!this.canChange() || files.length === 0) return null;
    let dir = "";
    if (folder.trim() !== "") {
      const checkedFolder = validatePath(folder);
      if (!checkedFolder.ok) return this.failNull(checkedFolder.error);
      dir = checkedFolder.path;
    }
    const listing = this.listing();
    const planned = new Map<string, string>();
    const taken = { has: (path: string) => path in listing || planned.has(path) };
    for (const { disk, rel } of files) {
      const wanted = validatePath(joinPath(dir, rel));
      if (!wanted.ok) return this.failNull(wanted.error);
      const path = taken.has(wanted.path) ? freeCopyName(baseName(wanted.path), dirOf(wanted.path), taken) : wanted.path;
      planned.set(path, disk);
    }
    const next = { ...this.ensureFiles() };
    for (const [path, disk] of planned) next[path] = { kind: "disk", path: disk };
    this.files = next;
    const opf = this.book!.opf_path;
    let opfText = await this.currentText(opf);
    const ids = manifestIds(opfText);
    for (const path of planned.keys()) {
      const id = manifestId(path, ids);
      ids.add(id);
      opfText = addItem(opfText, { id, path, mediaType: mediaTypeFor(path), opfPath: opf, spine: false });
    }
    await this.setText(opf, opfText);
    this.revision++;
    return [...planned.keys()];
  }

  /** Forgets empty folders that are one of `folders` or inside one (used when they are deleted). */
  forgetFolders(folders: string[]): void {
    this.emptyFolders = this.emptyFolders.filter((f) => !folders.some((folder) => isInside(f, folder)));
  }

  /** Other files that link to any of `names`: where each link is and how it is written. */
  async linksTo(names: string[]): Promise<{ file: string; href: string }[]> {
    const gone = new Set(names);
    const found: { file: string; href: string }[] = [];
    for (const name of Object.keys(this.listing())) {
      if (gone.has(name) || !hasReferences(name) || !isEditable(kindFor(name))) continue;
      const text = await this.currentText(name);
      for (const target of names) {
        for (const href of referencesTo(text, name, target)) found.push({ file: name, href });
      }
    }
    return found;
  }

  /**
   * Deletes files (edits to them are dropped) and removes them from the package file's manifest
   * and spine. Links to them are not changed; they are listed by `referencesTo` before this runs.
   */
  async deleteFiles(names: string[], options: { confirmed?: boolean } = {}): Promise<boolean> {
    if (!this.canChange() || names.length === 0) return false;
    const listing = this.listing();
    for (const name of names) {
      if (!(name in listing)) return this.fail(`"${name}" is not in the book.`);
      if (this.isProtected(name)) return this.fail(`"${baseName(name)}" cannot be deleted.`);
    }
    if (!options.confirmed) {
      const { ask } = await import("@tauri-apps/plugin-dialog");
      const label = names.length === 1 ? `"${baseName(names[0])}"` : `${names.length} files`;
      const ok = await ask(`Delete ${label}? It is removed when you save.`, { title: DIALOG_TITLE, kind: "warning" });
      if (!ok) return false;
    }

    const opf = this.book!.opf_path;
    let opfText = await this.currentText(opf);
    for (const name of names) opfText = removeItem(opfText, opf, name).opf;

    const next = { ...this.ensureFiles() };
    for (const name of names) {
      delete next[name];
      this.states.delete(name);
      this.dirty.delete(name);
    }
    this.files = next;
    this.closeTabs(new Set(names));
    await this.setText(opf, opfText);
    this.revision++;
    return true;
  }

  /** Creates a text file (for example a chapter), adds it to the manifest, and opens it for editing. */
  /**
   * Adds a new text file to the book. `manifest` is false when the caller has already written the
   * package entries for it (as a script's addChapter does).
   */
  async createText(path: string, text: string, spine: boolean, manifest = true): Promise<boolean> {
    if (!this.canChange()) return false;
    const checked = validatePath(path);
    if (!checked.ok) return this.fail(checked.error);
    const name = checked.path;
    if (name in this.listing()) return this.fail(`"${name}" already exists.`);

    const next = { ...this.ensureFiles(), [name]: { kind: "text" as const, spine } };
    this.files = next;
    const cm = await import("./cm");
    this.edited(name, await cm.makeState(kindFor(name), text, (s) => this.edited(name, s), false));
    if (manifest) await this.addToManifest(name, spine);
    this.openFile(name);
    this.revision++;
    return true;
  }

  /** Creates a chapter from the template, linked to the book's first stylesheet. */
  async createChapter(path: string): Promise<boolean> {
    const checked = validatePath(path);
    if (!checked.ok) return this.fail(checked.error);
    const sheet = Object.keys(this.listing())
      .filter((n) => n.endsWith(".css"))
      .sort()[0];
    const href = sheet ? relativeHref(dirOf(checked.path), sheet) : null;
    return this.createText(checked.path, chapterTemplate(baseName(checked.path).replace(/\.[^.]*$/, ""), href), true);
  }

  /**
   * Adds files from disk into `folder`. Binary files are copied in on save. Fails without
   * changing anything if any of the names is already taken.
   */
  async addFromDisk(diskPaths: string[], folder: string): Promise<boolean> {
    if (!this.canChange() || diskPaths.length === 0) return false;
    let dir = "";
    if (folder.trim() !== "") {
      const checkedFolder = validatePath(folder);
      if (!checkedFolder.ok) return this.fail(checkedFolder.error);
      dir = checkedFolder.path;
    }

    const listing = this.listing();
    const planned: { path: string; disk: string }[] = [];
    for (const disk of diskPaths) {
      const checked = validatePath(joinPath(dir, disk.split(/[\\/]/).pop() ?? ""));
      if (!checked.ok) return this.fail(checked.error);
      if (checked.path in listing || planned.some((p) => p.path === checked.path)) {
        return this.fail(`"${checked.path}" already exists.`);
      }
      planned.push({ path: checked.path, disk });
    }

    const next = { ...this.ensureFiles() };
    for (const { path, disk } of planned) next[path] = { kind: "disk", path: disk };
    this.files = next;

    const opf = this.book!.opf_path;
    let opfText = await this.currentText(opf);
    const ids = manifestIds(opfText);
    for (const { path } of planned) {
      const id = manifestId(path, ids);
      ids.add(id);
      opfText = addItem(opfText, { id, path, mediaType: mediaTypeFor(path), opfPath: opf, spine: false });
    }
    await this.setText(opf, opfText);
    this.revision++;
    return true;
  }

  /** Records a folder that has no files yet, so it can be a target for new files. */
  createFolder(path: string): boolean {
    if (!this.canChange()) return false;
    const checked = validatePath(path);
    if (!checked.ok) return this.fail(checked.error);
    const folder = checked.path;
    const exists =
      Object.keys(this.listing()).some((n) => n.startsWith(`${folder}/`)) || this.emptyFolders.includes(folder);
    if (exists) return this.fail(`"${folder}" already exists.`);
    this.emptyFolders = [...this.emptyFolders, folder];
    return true;
  }

  /**
   * Makes an image from disk the book's cover. The image is added under images/ (unless the
   * book already has that file), and the package file marks it as the cover.
   */
  async setCover(diskPath: string): Promise<boolean> {
    if (!this.canChange() || !this.book) return false;
    const opf = this.book.opf_path;
    const folder = joinPath(dirOf(opf), "images");
    const fileName = diskPath.split(/[\\/]/).pop() ?? "cover";
    const path = joinPath(folder, fileName);
    if (!(path in this.listing())) {
      if (!(await this.addFromDisk([diskPath], folder))) return false;
    }
    await this.setCoverPath(path);
    return true;
  }

  /** Removes the cover flag. The image stays in the book as an ordinary file. */
  async clearCover(): Promise<void> {
    if (!this.canChange() || !this.book) return;
    await this.setCoverPath(null);
  }

  private async setCoverPath(path: string | null): Promise<void> {
    const opf = this.book!.opf_path;
    const text = await this.currentText(opf);
    await this.setText(opf, setCover(text, opf, path));
  }

  /** Adds a new file's manifest item (and spine entry for a chapter) to the package file. */
  private async addToManifest(path: string, spine: boolean): Promise<void> {
    const opf = this.book!.opf_path;
    const text = await this.currentText(opf);
    const id = manifestId(path, manifestIds(text));
    await this.setText(opf, addItem(text, { id, path, mediaType: mediaTypeFor(path), opfPath: opf, spine }));
  }

  /** Throws away every unsaved change by reopening the book as it is on disk. */
  async discardAll(): Promise<void> {
    if (!this.book || this.blockedBySave()) return;
    const book = await api.openEpub(this.book.path);
    this.adopt(book);
    notify.info("Discarded unsaved changes.");
  }

  // ----------------------------------------------------------------- saving

  async save(): Promise<void> {
    // An external file in the active tab is saved to its own place on disk, with or without a book.
    if (this.active !== null && isExternalName(this.active)) {
      await this.saveExternal(this.active);
      return;
    }
    if (!this.book) return;
    // A copy made from another file has no place on disk yet, so Save asks where to keep it.
    if (this.unsavedCopy) {
      await this.saveAs();
      return;
    }
    await this.commit(null);
  }

  /**
   * Writes the book as one plain text file, with unsaved edits included. The book itself is not changed.
   */
  async exportText(): Promise<void> {
    if (!this.book) return;
    const { save } = await import("@tauri-apps/plugin-dialog");
    const stem = baseName(this.book.path).replace(/\.epub$/i, "");
    const dest = await save({ filters: [{ name: "Text", extensions: ["txt"] }], defaultPath: `${stem}.txt` });
    if (!dest) return;
    await this.syncWorking();
    const bytes = await api.exportText(this.book.opf_path, dest);
    notify.success(`Exported ${baseName(dest)} (${Math.max(1, Math.round(bytes / 1024))} KB)`);
  }

  /**
   * Writes the book as a MOBI file for Kindle, with unsaved edits included. The book itself is not changed.
   * Anything MOBI cannot hold is shown as a warning.
   */
  async exportMobi(): Promise<void> {
    if (!this.book) return;
    const { save } = await import("@tauri-apps/plugin-dialog");
    const stem = baseName(this.book.path).replace(/\.epub$/i, "");
    const dest = await save({ filters: [{ name: "MOBI", extensions: ["mobi"] }], defaultPath: `${stem}.mobi` });
    if (!dest) return;
    await this.syncWorking();
    const summary = await api.exportMobi(this.book.opf_path, dest);
    notify.success(`Exported ${baseName(dest)}: ${summary.chapters} chapter${summary.chapters === 1 ? "" : "s"}, ${summary.images} image${summary.images === 1 ? "" : "s"}.`);
    if (summary.skipped.length > 0) {
      notify.warning(`Not carried over: ${summary.skipped.join(", ")}.`);
    }
  }

  async saveAs(): Promise<void> {
    if (!this.book) return;
    const { save } = await import("@tauri-apps/plugin-dialog");
    const dest = await save({ filters: [EPUB_FILTER], defaultPath: this.title || "book.epub" });
    if (!dest) return;
    await this.commit(dest);
  }

  /** What the save writes for each file of a changed structure. */
  private buildLayout(states: Map<string, EditorState>): LayoutEntry[] {
    const layout: LayoutEntry[] = [];
    for (const [name, origin] of Object.entries(this.files ?? {})) {
      if (states.has(name) || origin.kind === "text") {
        layout.push({ name, from: { kind: "text" } });
      } else if (origin.kind === "archive") {
        layout.push({ name, from: { kind: "archive", name: origin.name } });
      } else {
        layout.push({ name, from: { kind: "disk", path: origin.path } });
      }
    }
    return layout;
  }

  /**
   * Saves on a background thread (in Rust). A progress toast shows the work and offers
   * Cancel; the window stays usable meanwhile. The outcome is reported as a toast.
   */
  /** Resolves true when the file was written. */
  private async commit(dest: string | null): Promise<boolean> {
    if (!this.book) return false;
    if (this.saving) {
      notify.info("A save is already in progress.");
      return false;
    }

    // Snapshot the states being saved so edits made during the save are not lost.
    const snapshot = new Map(this.states);
    const changes = Store.toChanges(snapshot);
    const layout = this.files === null ? null : this.buildLayout(snapshot);
    const name = baseName(dest ?? this.book.path);
    const progress = notify.progress(`Saving ${name}…`, {
      actions: [{ label: "Cancel", run: () => void api.cancelSave() }],
    });

    let finish: () => void = () => {};
    this.saveDone = new Promise<void>((resolve) => (finish = resolve));
    this.saving = true;
    try {
      const outcome = await runSave(
        dest,
        changes,
        (p) => {
          const fraction = p.total > 0 ? p.done / p.total : 0;
          progress.update(fraction, `Saving ${name}… ${Math.floor(fraction * 100)}%`);
        },
        layout,
      );

      if (outcome.status === "ok" && outcome.book) {
        this.book = outcome.book;
        this.unsavedCopy = false;
        for (const [n, saved] of snapshot) {
          if (this.states.get(n) === saved) {
            this.dirty.delete(n);
            this.states.delete(n);
          }
        }
        this.files = null;
        this.emptyFolders = [];
        this.refreshSpine();
        this.revision++;
        progress.succeed(dest ? `Saved as ${baseName(dest)}` : `Saved ${name}`);
        return true;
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
    return false;
  }

  /**
   * Saves the open book to its own file, for a script's ctx.save(). Unlike save(), it saves the book even
   * when an external file tab is active. Rejects when the save fails or is cancelled, so the script can see it.
   */
  async saveBook(): Promise<void> {
    if (!this.book) throw new Error("No book is open to save.");
    if (this.saving) throw new Error("A save is already in progress.");
    if (!(await this.commit(null))) throw new Error("The save did not finish.");
  }

  /** Resolves once any running save has finished (used before quitting). */
  async idle(): Promise<void> {
    await this.saveDone;
  }
}

export const store = new Store();
