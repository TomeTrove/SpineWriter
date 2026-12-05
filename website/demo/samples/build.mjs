// Builds every sample into website/public/samples. Run with: npm run samples (from the website folder).
// The covers come from covers.mjs (run it first). Needs only Node.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { buildNovel } from "./novel.mjs";
import { buildWebtoon } from "./webtoon.mjs";
import { buildManga } from "./manga.mjs";
import { buildPictureBook } from "./picture-book.mjs";
import { buildPoetry } from "./poetry.mjs";
import { buildArabic } from "./arabic.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const outDir = join(here, "..", "..", "public", "samples");
const cover = (name) => readFileSync(join(here, "build", "covers", `${name}.png`));
mkdirSync(outDir, { recursive: true });

const books = {
  "the-lantern-keeper": () => buildNovel(cover("the-lantern-keeper")),
  "the-lamp-cat": () => buildWebtoon(cover("the-lamp-cat")),
  "the-paper-boat": () => buildManga(cover("the-paper-boat")),
  "pip-and-the-moon": () => buildPictureBook(cover("pip-and-the-moon")),
  "tide-table": () => buildPoetry(cover("tide-table")),
  "the-lantern-ar": () => buildArabic(cover("the-lantern-ar")),
};

for (const [name, make] of Object.entries(books)) {
  const file = join(outDir, `${name}.epub`);
  writeFileSync(file, make());
  console.log("wrote", file);
}
