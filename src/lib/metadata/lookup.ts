// Compares a book's metadata with a book found online, and works out what applying the ticked fields
// does to the book. Pure, so it can be tested without the app.
import type { FoundBook, Metadata } from "../api";

export type FieldKey =
  | "title"
  | "authors"
  | "publisher"
  | "date"
  | "language"
  | "description"
  | "subjects"
  | "isbn"
  | "link";

export interface DiffRow {
  key: FieldKey;
  label: string;
  /** The book's value now, as text. */
  current: string;
  /** The found value, as text. */
  found: string;
  /** Ticked by default: the book has nothing for this field, or the change only adds to it. */
  ticked: boolean;
}

const LABELS: Record<FieldKey, string> = {
  title: "Title",
  authors: "Authors",
  publisher: "Publisher",
  date: "Publication date",
  language: "Language",
  description: "Description",
  subjects: "Subjects (added)",
  isbn: "ISBN",
  link: "Web link (added)",
};

/** Text comparison that ignores case and spacing at the ends. */
function same(a: string, b: string): boolean {
  return a.trim().toLowerCase() === b.trim().toLowerCase();
}

/** An ISBN with hyphens and spaces removed, for comparing. */
function digits(isbn: string): string {
  return isbn.replace(/[\s-]/g, "").toUpperCase();
}

/**
 * The fields where the found book has something the book does not have, or something different.
 * A field the book leaves empty is ticked, so the usual case is one click. A field that already has a
 * different value starts unticked, so nothing is overwritten by accident. Subjects and the web link are
 * only ever added, so they start ticked.
 */
export function diffMetadata(current: Metadata, found: FoundBook): DiffRow[] {
  const rows: DiffRow[] = [];
  const add = (key: FieldKey, now: string, next: string, ticked: boolean) =>
    rows.push({ key, label: LABELS[key], current: now, found: next, ticked });

  if (found.title && !same(current.title, found.title)) {
    add("title", current.title, found.title, current.title.trim() === "");
  }
  const authors = found.authors.join(", ");
  if (authors && !same(current.creators.join(", "), authors)) {
    add("authors", current.creators.join(", "), authors, current.creators.length === 0);
  }
  if (found.publisher && !same(current.publisher, found.publisher)) {
    add("publisher", current.publisher, found.publisher, current.publisher.trim() === "");
  }
  if (found.date && !same(current.date, found.date)) {
    add("date", current.date, found.date, current.date.trim() === "");
  }
  if (found.language && !same(current.language, found.language)) {
    add("language", current.language, found.language, current.language.trim() === "");
  }
  if (found.description && !same(current.description, found.description)) {
    add("description", current.description, found.description, current.description.trim() === "");
  }
  if (found.isbn && digits(current.isbn) !== digits(found.isbn)) {
    add("isbn", current.isbn, found.isbn, digits(current.isbn) === "");
  }
  const newSubjects = found.subjects.filter((s) => !current.subjects.some((c) => same(c.label, s)));
  if (newSubjects.length > 0) {
    add("subjects", current.subjects.map((c) => c.label).join(", "), newSubjects.join(", "), true);
  }
  if (found.link && !current.links.some((l) => same(l, found.link))) {
    add("link", current.links.join(", "), found.link, true);
  }
  return rows;
}

/**
 * The book's metadata after the ticked fields are applied. Everything else is kept. Authors replace the
 * author list and leave other contributors alone; subjects and links are added to.
 */
export function applyRows(current: Metadata, found: FoundBook, ticked: ReadonlySet<FieldKey>): Metadata {
  const out = structuredClone(current);
  if (ticked.has("title")) out.title = found.title;
  if (ticked.has("authors")) out.creators = [...found.authors];
  if (ticked.has("publisher")) out.publisher = found.publisher;
  if (ticked.has("date")) out.date = found.date;
  if (ticked.has("language")) out.language = found.language;
  if (ticked.has("description")) out.description = found.description;
  if (ticked.has("isbn")) out.isbn = found.isbn;
  if (ticked.has("subjects")) {
    for (const subject of found.subjects) {
      if (!out.subjects.some((c) => same(c.label, subject))) {
        out.subjects.push({ label: subject, authority: "", term: "" });
      }
    }
  }
  if (ticked.has("link") && found.link && !out.links.some((l) => same(l, found.link))) {
    out.links.push(found.link);
  }
  return out;
}

/** The image type of some bytes, from their first bytes. Null for anything that is not an image this app takes. */
export function sniffImageExt(bytes: Uint8Array): "jpg" | "png" | "gif" | "webp" | null {
  const ascii = (at: number, text: string) =>
    bytes.length >= at + text.length && [...text].every((c, i) => bytes[at + i] === c.charCodeAt(0));
  if (bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) return "jpg";
  if (bytes.length >= 4 && bytes[0] === 0x89 && ascii(1, "PNG")) return "png";
  if (ascii(0, "GIF8")) return "gif";
  if (ascii(0, "RIFF") && ascii(8, "WEBP")) return "webp";
  return null;
}

/**
 * A file name for a cover found online, in the book's images: `cover-online.jpg`, then `cover-online-2.jpg`,
 * and so on, so it never replaces a file that is already in the book.
 */
export function freeCoverName(existing: string[], ext: string): string {
  const taken = (name: string) => existing.some((p) => p === name || p.endsWith(`/${name}`));
  for (let n = 1; ; n++) {
    const name = n === 1 ? `cover-online.${ext}` : `cover-online-${n}.${ext}`;
    if (!taken(name)) return name;
  }
}
