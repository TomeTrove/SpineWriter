import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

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
};

/** A text file outside the book as read: its text (LF endings) and what to restore on save. */
export interface ExternalText {
  text: string;
  crlf: boolean;
  bom: boolean;
}
