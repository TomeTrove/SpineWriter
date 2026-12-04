import { defineScript } from "spinewriter";
// "./helpers" is a file next to this one. A package can also reach shared files with "@/",
// which means "from the scripts folder", e.g. import { x } from "@/shared/y".
import { slugify } from "./helpers";

// This folder is a package: running it runs main.ts, and helpers.ts is imported from here.
// It logs what each chapter would be called, without changing the book.
export default defineScript(async (epub, ctx) => {
  const chapters = epub.chapters();
  for (const chapter of chapters) {
    const title = (await chapter.text()).split("\n")[0] ?? chapter.href;
    ctx.log(`${chapter.href} -> ${slugify(title)}.xhtml`);
  }
  ctx.log(`${chapters.length} chapter(s) checked.`);
});
