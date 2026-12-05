import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isWebAddress } from "./metadata/links";

export type Kind = "html" | "css" | "xml" | "text" | "image" | "font" | "audio" | "video" | "other";

export interface EntryInfo {
  name: string;
  size: number;
  kind: Kind;
}

export interface BookInfo {
  path: string;
  title: string;
  opf_path: string;
  spine: string[];
  entries: EntryInfo[];
  /** Chapter entry name -> its read-aloud (SMIL) entry name. */
  overlays: Record<string, string>;
  media_active_class: string | null;
  media_playback_class: string | null;
}

export interface Chapter {
  title: string;
  start_ms: number;
}

/** Tags, chapters and cover of an audio file (standalone or inside the EPUB). */
export interface AudioInfo {
  path: string;
  title: string;
  artist: string;
  album: string;
  chapters: Chapter[];
  has_cover: boolean;
}

/** One read-aloud sentence: a fragment of a chapter and the audio range that speaks it. */
export interface Par {
  id: string;
  text_entry: string;
  fragment: string;
  audio_entry: string;
  begin_ms: number;
  end_ms: number;
}

/** A collection the book belongs to, other than its series. `kind` is "set" or "series" (or empty). */
export interface Collection {
  name: string;
  kind: string;
  position: string;
}

/** A person with a role: `role` is a MARC relator code such as "nrt". */
export interface Contributor {
  name: string;
  role: string;
}

/** A subject of the book. `authority` and `term` are empty when it has no scheme (see subjects.rs). */
export interface Subject {
  label: string;
  authority: string;
  term: string;
}

/** Dublin Core fields of the book, as edited in the Metadata tab. */
export interface Metadata {
  title: string;
  creators: string[];
  language: string;
  publisher: string;
  description: string;
  date: string;
  subjects: Subject[];
  rights: string;
  /** Series name and position (the book's collection). */
  series: string;
  series_index: string;
  /** Collections the book belongs to, other than its series. */
  collections: Collection[];
  /** People with a role other than author (narrator, translator, illustrator, editor, …). */
  contributors: Contributor[];
  /** Read-only: shown in the form but never written. */
  identifier: string;
  /** ISBN-10 or ISBN-13 digits, with or without hyphens. Empty when the book has none. */
  isbn: string;
  /** Web pages about the book (dc:relation), one per entry. */
  links: string[];
  /** Resources the book was derived from (dc:source), one per entry. */
  sources: string[];
}

/** A book found online (see lookup.rs). `source` names the service it came from. */
export interface FoundBook {
  source: string;
  id: string;
  title: string;
  authors: string[];
  publisher: string;
  date: string;
  language: string;
  description: string;
  subjects: string[];
  isbn: string;
  link: string;
  cover_url: string;
}

export interface LookupResult {
  matches: FoundBook[];
  /** Why a source gave no results, for example when it is busy. */
  notes: string[];
}

/** Where a file of the saved book gets its bytes from (see `Source` in epub.rs). */
export type LayoutSource = { kind: "archive"; name: string } | { kind: "text" } | { kind: "disk"; path: string };

/** One file of the saved book, in order. Files left out of the layout are deleted. */
export interface LayoutEntry {
  name: string;
  from: LayoutSource;
}

export interface SaveProgress {
  id: number;
  done: number;
  total: number;
}

export interface SaveFinished {
  id: number;
  status: "ok" | "cancelled" | "error";
  book?: BookInfo;
  message?: string;
}

/**
 * Saves `changes` (entry name -> new text) to `dest`, or in place when `dest` is null.
 *
 * The save runs on a background thread in Rust. Progress is passed to `onProgress`, and the
 * promise resolves with how it ended. Listeners are registered before the job starts, so no
 * event can be missed.
 */
export async function runSave(
  dest: string | null,
  changes: Record<string, string>,
  onProgress: (progress: SaveProgress) => void,
  layout: LayoutEntry[] | null = null,
): Promise<SaveFinished> {
  let resolveDone: (finished: SaveFinished) => void = () => {};
  const done = new Promise<SaveFinished>((resolve) => (resolveDone = resolve));
  const offProgress = await listen<SaveProgress>("save-progress", (e) => onProgress(e.payload));
  const offFinished = await listen<SaveFinished>("save-finished", (e) => resolveDone(e.payload));
  try {
    await invoke<number>("start_save", { dest, changes, layout });
    return await done;
  } finally {
    offProgress();
    offFinished();
  }
}

/** Typed wrappers around the Rust commands in src-tauri/src/lib.rs. */
export const api = {
  initialPath: () => invoke<string | null>("initial_path"),

  /** Opens a web address in the default browser. Anything that is not http or https is refused. */
  openLink: async (url: string): Promise<void> => {
    if (!isWebAddress(url)) throw new Error(`"${url}" is not a web address.`);
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url.trim());
  },

  openEpub: (path: string) => invoke<BookInfo>("open_epub", { path }),

  /** Creates a new book at `dest` (title from the file name) and returns it opened. */
  createEpub: (dest: string, language: string, rights: string) =>
    invoke<BookInfo>("create_epub", { dest, language, rights }),

  readText: (name: string) => invoke<string>("read_text", { name }),

  /**
   * Bytes of a file in the working book, by its current name (unsaved files included).
   * Raw bytes come back as an ArrayBuffer (see `read_bytes` in lib.rs).
   */
  readBytes: async (name: string) =>
    new Uint8Array(await invoke<ArrayBuffer>("read_bytes", { name })),

  /** Asks the running background save to stop (the original file is kept). */
  cancelSave: () => invoke<void>("cancel_save"),

  /** Opens a standalone audio file (File > Open) in the player. */
  openAudio: (path: string) => invoke<AudioInfo>("open_audio", { path }),

  /** Tags, chapters and cover of audio stored inside the open EPUB. */
  openEntryAudio: (name: string) => invoke<AudioInfo>("open_entry_audio", { name }),

  /** Unpacks a large compressed entry (video) to the cache before it plays. */
  prepareEntry: (name: string) => invoke<boolean>("prepare_entry", { name }),

  /** Sentences of a read-aloud chapter, from its SMIL file. */
  readOverlay: (smil: string) => invoke<Par[]>("read_overlay", { smil }),

  /**
   * The working book the viewers show: unsaved text by current name, and the layout when the
   * structure has changed (null while it matches the saved book).
   */
  setOverlay: (changes: Record<string, string>, layout: LayoutEntry[] | null) =>
    invoke<void>("set_overlay", { changes, layout }),

  parseMetadata: (opf: string) => invoke<Metadata>("parse_metadata", { opf }),

  /** Returns the OPF text with its metadata replaced. */
  applyMetadata: (opf: string, metadata: Metadata) =>
    invoke<string>("apply_metadata", { opf, metadata }),

  /** Folder holding the user's scripts (created with the examples on first use). */
  scriptsDir: () => invoke<string>("scripts_dir"),

  /** Lets the user point the Scripts tab at another folder. */
  setScriptsDir: (path: string) => invoke<string>("set_scripts_dir", { path }),

  /** File names of the scripts in the scripts folder, sorted. */
  listScripts: () => invoke<string[]>("list_scripts"),

  readScript: (name: string) => invoke<string>("read_script", { name }),

  /** Creates a package: a folder in the scripts folder with a main.ts that runs it. Resolves with the main.ts path. */
  newPackage: (name: string) => invoke<string>("new_package", { name }),

  /** Deletes one script file in the scripts folder. Folders are kept. */
  deleteScript: (name: string) => invoke<void>("delete_script", { name }),

  /** Saves the text of an existing script in the scripts folder. */
  writeScript: (name: string, text: string) => invoke<void>("write_script", { name, text }),

  /** Creates a script from the template; returns its file name. */
  newScript: (name: string) => invoke<string>("new_script", { name }),

  /** Writes a file next to the open book. Rejects with "exists:..." when it is there and overwrite is false. */
  exportFile: (name: string, text: string, overwrite: boolean) =>
    invoke<void>("export_file", { name, text, overwrite }),

  /** Text of settings.json in the app data folder ("{}" if it does not exist yet). */
  readSettings: () => invoke<string>("read_settings"),

  /** Saves settings.json. Rejects with a message when the text is not valid JSON. */
  writeSettings: (json: string) => invoke<void>("write_settings", { json }),

  settingsPath: () => invoke<string>("settings_path"),

  /** Reads a text file the user chose, outside the book. Line endings and a BOM are reported. */
  openExternal: (path: string) => invoke<ExternalText>("open_external", { path }),

  /** Writes an opened external file back. Only paths opened this session are accepted. */
  writeExternal: (path: string, text: string, crlf: boolean, bom: boolean) =>
    invoke<void>("write_external", { path, text, crlf, bom }),

  /** Starts Chrome for a script (headless or not). `customPath` is the Chrome location from Settings, or "". Resolves with the DevTools port. */
  chromeLaunch: (customPath: string, headless: boolean) => invoke<number>("chrome_launch", { customPath, headless }),

  /**
   * Uses the Chrome already listening on `port`, or starts one there with the named profile ("" for a
   * temporary one). Resolves with the port and whether this app started the browser.
   */
  chromeOpen: (port: number, customPath: string, headless: boolean, profile: string) =>
    invoke<{ port: number; launched: boolean }>("chrome_open", { port, customPath, headless, profile }),

  /** Keeps a script's image bytes in the app until the run is applied. Resolves with where they are kept. */
  stashFile: (name: string, bytes: Uint8Array) =>
    invoke<string>("stash_script_file", bytes, { headers: { "x-file-name": name } }),

  /** Keeps a cover found online under its own file name. Resolves with where it is kept. */
  stashCover: (name: string, bytes: Uint8Array) =>
    invoke<string>("stash_cover", bytes, { headers: { "x-file-name": name } }),

  /**
   * Converts a Word, OpenDocument, RTF or Kindle file to a new EPUB in the cache folder and opens that
   * copy. The original file is not changed.
   */
  openDocument: (path: string) => invoke<OpenedDocument>("open_document", { path }),

  /** Files and folders copied in the system's file manager, folders expanded to their files. */
  clipboardFiles: () => invoke<ClipboardFile[]>("clipboard_files"),

  /** Writes the open book as one plain text file. Resolves with the size in bytes. */
  exportText: (opf: string, dest: string) => invoke<number>("export_txt", { opf, dest }),

  /** Writes the open book as a MOBI file for Kindle. Resolves with what was written and what was left out. */
  exportMobi: (opf: string, dest: string) => invoke<MobiSummary>("export_mobi", { opf, dest }),

  /** Searches Open Library and Google Books. Sources that fail are named in `notes`. */
  searchBooks: (query: string) => invoke<LookupResult>("search_books", { query }),

  /** Fills in a found book's description where the search does not give it. */
  lookupDetails: (book: FoundBook) => invoke<FoundBook>("lookup_details", { book }),

  /** The bytes of a cover image from one of the lookup's image hosts. */
  fetchCover: async (url: string) => new Uint8Array(await invoke<ArrayBuffer>("fetch_cover", { url })),

  /** Attaches to a Chrome already running with --remote-debugging-port on this port. */
  chromeConnect: (port: number) => invoke<number>("chrome_connect", { port }),

  /** Opens a page in the browser and resolves with its id. */
  chromeNewPage: (url: string) => invoke<string>("chrome_new_page", { url }),

  /** Sends a Chrome DevTools Protocol command to a page and resolves with its result. */
  chromeSend: (pageId: string, method: string, params: Record<string, unknown>, timeoutMs: number) =>
    invoke<unknown>("chrome_send", { pageId, method, params, timeoutMs }),

  chromeClosePage: (pageId: string) => invoke<void>("chrome_close_page", { pageId }),

  /** Ends the browser session: closes its pages, and stops Chrome if the app started it. */
  chromeClose: () => invoke<void>("chrome_close"),
};

/** A file on the system clipboard: where it is, and its path inside what was copied (see clipboard.rs). */
export interface ClipboardFile {
  path: string;
  relative: string;
}

/** A document opened as a new EPUB: the book, and what the conversion held or left out. */
export interface OpenedDocument {
  book: BookInfo;
  summary: { chapters: number; images: number; notes: number; skipped: string[] };
}

/** What a MOBI export wrote (see `Summary` in src-tauri/src/mobi/mod.rs). */
export interface MobiSummary {
  chapters: number;
  images: number;
  skipped: string[];
  bytes: number;
}

/** A text file outside the book as read: its text (LF endings) and what to restore on save. */
export interface ExternalText {
  text: string;
  crlf: boolean;
  bom: boolean;
}
