import { invoke } from "@tauri-apps/api/core";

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

/** Dublin Core fields of the book, as edited in the Metadata tab. */
export interface Metadata {
  title: string;
  creators: string[];
  language: string;
  publisher: string;
  description: string;
  date: string;
  subjects: string[];
  rights: string;
  /** Read-only: shown in the form but never written. */
  identifier: string;
}

/** Typed wrappers around the Rust commands in src-tauri/src/lib.rs. */
export const api = {
  initialPath: () => invoke<string | null>("initial_path"),

  openEpub: (path: string) => invoke<BookInfo>("open_epub", { path }),

  /** Creates a new book at `dest` (title from the file name) and returns it opened. */
  createEpub: (dest: string) => invoke<BookInfo>("create_epub", { dest }),

  readText: (name: string) => invoke<string>("read_text", { name }),

  /** Raw bytes come back as an ArrayBuffer (see `read_bytes` in lib.rs). */
  readBytes: async (name: string) =>
    new Uint8Array(await invoke<ArrayBuffer>("read_bytes", { name })),

  /** Writes `changes` (entry name -> new text) and returns the reopened book. */
  saveEpub: (dest: string | null, changes: Record<string, string>) =>
    invoke<BookInfo>("save_epub", { dest, changes }),

  /** Opens a standalone audio file (File > Open) in the player. */
  openAudio: (path: string) => invoke<AudioInfo>("open_audio", { path }),

  /** Tags, chapters and cover of audio stored inside the open EPUB. */
  openEntryAudio: (name: string) => invoke<AudioInfo>("open_entry_audio", { name }),

  /** Unpacks a large compressed entry (video) to the cache before it plays. */
  prepareEntry: (name: string) => invoke<boolean>("prepare_entry", { name }),

  /** Sentences of a read-aloud chapter, from its SMIL file. */
  readOverlay: (smil: string) => invoke<Par[]>("read_overlay", { smil }),

  /** Unsaved text the reader should show instead of the archive's version. */
  setOverlay: (changes: Record<string, string>) => invoke<void>("set_overlay", { changes }),

  parseMetadata: (opf: string) => invoke<Metadata>("parse_metadata", { opf }),

  /** Returns the OPF text with its metadata replaced. */
  applyMetadata: (opf: string, metadata: Metadata) =>
    invoke<string>("apply_metadata", { opf, metadata }),
};
