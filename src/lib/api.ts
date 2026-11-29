import { invoke } from "@tauri-apps/api/core";

export type Kind = "html" | "css" | "xml" | "text" | "image" | "font" | "audio" | "other";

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

  /** Unsaved text the reader should show instead of the archive's version. */
  setOverlay: (changes: Record<string, string>) => invoke<void>("set_overlay", { changes }),

  parseMetadata: (opf: string) => invoke<Metadata>("parse_metadata", { opf }),

  /** Returns the OPF text with its metadata replaced. */
  applyMetadata: (opf: string, metadata: Metadata) =>
    invoke<string>("apply_metadata", { opf, metadata }),
};
