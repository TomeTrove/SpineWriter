// Everything that says what the site is. Change the words here, not in the pages.

export const SITE = {
  name: "SpineWriter",
  tagline: "A fast EPUB editor",
  heroLine: "Edit the code of an EPUB, listen to it, and script it.",
  description:
    "A fast EPUB editor: code-level editing, a Reader with audio and read-aloud, file management, Find & Replace and TypeScript scripts.",
  /** The public address of the site, without the base path. Used for link previews. */
  origin: process.env.NEXT_PUBLIC_SITE_ORIGIN ?? "https://keeganbruer.github.io",
  repo: "https://github.com/KeeganBruer/SpineWriter",
  /** The Discord server's invite link: help and talk with other users. */
  discord: "https://discord.gg/3nnaXKBtwd",
};

/** The six feature cards on the home page. The icon is a short glyph shown in the card. */
export const FEATURES: { icon: string; title: string; details: string }[] = [
  {
    icon: "✎",
    title: "Edit the book's code",
    details:
      "Open any file in the book, from chapters and stylesheets to the package file, in a fast code editor with syntax colours and line numbers.",
  },
  {
    icon: "▶",
    title: "Read, listen and follow along",
    details:
      "A Reader with the reading order, audio and video playback, chapter markers, and read-aloud that highlights each sentence as it is spoken.",
  },
  {
    icon: "❡",
    title: "Metadata and cover",
    details:
      "Edit title, authors, publisher, subjects and more, and set the cover image for both EPUB 3 and EPUB 2 readers.",
  },
  {
    icon: "⇄",
    title: "Files that stay linked",
    details:
      "Move, rename, delete and create chapters and files. Links, images, stylesheets, the manifest and the reading order are updated for you.",
  },
  {
    icon: "⌕",
    title: "Find & Replace across the book",
    details:
      "Search every text file, including unsaved edits, with match case, whole word and regular expressions with capture groups.",
  },
  {
    icon: "{ }",
    title: "TypeScript scripts",
    details:
      "Write small scripts that change the book, run them safely in a sandbox, preview with a dry run, and review the results before you save.",
  },
];

/** The screenshots in the showcase, each with its caption and the guide page it belongs to. */
export const SHOWCASE: { image: string; alt: string; caption: string; docs: string; size?: { width: number; height: number } }[] = [
  {
    image: "reader.png",
    alt: "The Reader with the reading order on the right",
    caption: "The Reader, with the reading order on the right",
    docs: "reader",
  },
  {
    image: "files-menu.png",
    alt: "The file tree with a right-click menu",
    caption: "Files: a tree of the book with a right-click menu",
    docs: "files",
  },
  {
    image: "metadata.png",
    alt: "The Metadata tab with a cover",
    caption: "Metadata and cover",
    docs: "metadata",
  },
  {
    image: "find.png",
    alt: "Find and replace results grouped by file",
    caption: "Find & Replace, grouped by file",
    docs: "find-replace",
  },
  {
    image: "scripts.png",
    alt: "A script in the Scripts tab with its log",
    caption: "Scripts: an editor with its log",
    docs: "scripts",
  },
];

/** The size of the app window in the screenshots. Images have their own size if it differs. */
export const SHOT_SIZE = { width: 1440, height: 900 };
