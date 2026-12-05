// The sample EPUBs on the Samples page. Each has a file in public/samples (or null for a sample that is
// not published yet). Built by demo/samples/build.mjs.
import fs from "node:fs";
import path from "node:path";

export type SampleGroup = "Text" | "Comics" | "Audio";

export interface Sample {
  slug: string;
  title: string;
  kind: string;
  group: SampleGroup;
  /** Chapters or episodes, when the book has them. */
  chapters?: number;
  /** One line on what the book is good for trying. */
  blurb: string;
  /** The EPUB's file name in public/samples, or null while it is coming soon. */
  file: string | null;
  /** The cover thumbnail in public/samples/thumbs. */
  thumb?: string;
  /** A short note shown on a card that is coming soon. */
  comingSoon?: string;
}

export const SAMPLES: Sample[] = [
  {
    slug: "the-lantern-keeper",
    title: "The Lantern Keeper",
    kind: "Novel",
    group: "Text",
    chapters: 10,
    blurb: "A complete short novel: chapters, a table of contents, and links between them.",
    file: "the-lantern-keeper.epub",
    thumb: "the-lantern-keeper.jpg",
  },
  {
    slug: "tide-table",
    title: "Tide Table",
    kind: "Poetry",
    group: "Text",
    blurb: "Five short poems in two parts, with the line breaks kept and a nested contents list.",
    file: "tide-table.epub",
    thumb: "tide-table.jpg",
  },
  {
    slug: "the-lantern-ar",
    title: "الفانوس (The Lantern)",
    kind: "Right-to-left story",
    group: "Text",
    blurb: "A very short story in Arabic, read from right to left.",
    file: "the-lantern-ar.epub",
    thumb: "the-lantern-ar.jpg",
  },
  {
    slug: "the-lamp-cat",
    title: "The Lamp Cat",
    kind: "Webtoon",
    group: "Comics",
    chapters: 3,
    blurb: "Three episodes of vertical-scroll comics, with the dialogue drawn into the panels.",
    file: "the-lamp-cat.epub",
    thumb: "the-lamp-cat.jpg",
  },
  {
    slug: "the-paper-boat",
    title: "The Paper Boat",
    kind: "Manga",
    group: "Comics",
    blurb: "A fixed-layout black-and-white comic that reads right to left.",
    file: "the-paper-boat.epub",
    thumb: "the-paper-boat.jpg",
  },
  {
    slug: "pip-and-the-moon",
    title: "Pip and the Moon",
    kind: "Picture book",
    group: "Comics",
    blurb: "A fixed-layout picture book: one line of text on each illustrated page.",
    file: "pip-and-the-moon.epub",
    thumb: "pip-and-the-moon.jpg",
  },
  {
    slug: "the-lantern-keeper-read-aloud",
    title: "The Lantern Keeper, read aloud",
    kind: "Read-aloud (media overlay)",
    group: "Audio",
    blurb: "The novel with a narration that highlights each sentence as it is read.",
    file: null,
    comingSoon: "Coming soon",
  },
  {
    slug: "audiobook",
    title: "Audiobook sample",
    kind: "Audiobook",
    group: "Audio",
    blurb: "A book made only of audio tracks, with chapter markers.",
    file: null,
    comingSoon: "Coming soon",
  },
];

/** The size of a sample's file, formatted for the page (for example "98 KB"), or null when it has no file. */
export function sampleSize(file: string | null): string | null {
  if (!file) return null;
  const bytes = fs.statSync(path.join(process.cwd(), "public", "samples", file)).size;
  return bytes >= 1024 * 1024 ? `${(bytes / (1024 * 1024)).toFixed(1)} MB` : `${Math.round(bytes / 1024)} KB`;
}
