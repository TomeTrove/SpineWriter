import { defineScript } from "spinewriter";

// Example: tidy common text problems across every chapter.
// Run it from the Scripts tab. Changes become unsaved edits you can review and save.
export default defineScript(async (epub, ctx) => {
  // " " is a non-breaking space, written as an escape so it is visible in the source.
  const nbsp = await epub.replaceText(" ", " ");
  const dashes = await epub.replaceText(" -- ", " — ");
  const quotes = await epub.replaceText(/\s+([!?;:])/g, "$1");

  ctx.log(`non-breaking spaces: ${nbsp}, double hyphens: ${dashes}, space before punctuation: ${quotes}`);
});
