import { api, type Metadata } from "../api";
import { store } from "../state.svelte";
import { coverPath } from "../files/opf";

export interface BookMetadata {
  meta: Metadata;
  /** Where the cover image is in the book, or null when the book has none. */
  coverPath: string | null;
}

/** Reads the book's metadata as the app holds it now, unsaved edits included. */
export async function readBookMetadata(opfPath: string): Promise<BookMetadata> {
  const opf = await store.currentText(opfPath);
  const meta = await api.parseMetadata(opf);
  return { meta, coverPath: coverPath(opf, opfPath) ?? null };
}
