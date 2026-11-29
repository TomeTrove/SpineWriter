import { defineScript } from "spinewriter";

// Example: edit metadata. Only the package file (the OPF) is touched.
// Run it from the Scripts tab. Changes become unsaved edits you can review and save.
export default defineScript(async (epub, ctx) => {
  ctx.log(`before: "${epub.title}" by ${epub.authors.join(", ")}`);

  epub.setMeta("publisher", "Edited with SpineWriter");
  if (!epub.language) epub.language = "en";

  // Example: strip a suffix from the title if it is there.
  epub.title = (epub.title ?? "").replace(/\s*\(Unabridged\)$/, "");

  ctx.log(`after:  "${epub.title}"`);
});
