import { defineScript } from "spinewriter";

// Opens a web page in Chrome and adds its text to the book as a new chapter at the end.
// Asks for the address each run. Needs "Allow scripts to control Chrome" turned on in
// Settings > General; each run asks once before it first uses Chrome. A dry run only says
// what it would do.
//
// The selector picks the element that holds the text you want (for example "article" or
// "#content"). The selector "body" takes the whole page.
const CONTENT_SELECTOR = "body";
/** Where the chapter goes if you do not type another place. */
const DEFAULT_CHAPTER_PATH = "OEBPS/text/scraped.xhtml";

/** Escapes text so it can sit inside XHTML. */
function escapeXml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

export default defineScript(async (epub, ctx) => {
  const answer = await ctx.prompt("Address of the page to read", { default: "https://", okLabel: "Read page" });
  if (answer === null) {
    ctx.log("Cancelled. Nothing was changed.");
    return;
  }
  let url: URL;
  try {
    url = new URL(answer.trim());
  } catch {
    throw new Error(`"${answer}" is not a web address.`);
  }
  if (url.protocol !== "https:" && url.protocol !== "http:") {
    throw new Error(`"${answer}" must start with https:// or http://.`);
  }

  // The chapter's place in the book, e.g. "OEBPS/text/scraped.xhtml". It must be a new XHTML file.
  const typed = await ctx.prompt("Where in the book should the chapter go?", {
    default: DEFAULT_CHAPTER_PATH,
    title: "Chapter file",
    okLabel: "Use this file",
  });
  if (typed === null) {
    ctx.log("Cancelled. Nothing was changed.");
    return;
  }
  const chapterPath = typed.trim();
  if (!chapterPath.endsWith(".xhtml") || chapterPath.startsWith("/") || chapterPath.includes("..")) {
    throw new Error(`"${chapterPath}" must be a path inside the book ending in .xhtml, such as OEBPS/text/scraped.xhtml.`);
  }
  if (epub.hasFile(chapterPath)) {
    throw new Error(`${chapterPath} is already in the book. Choose another file name.`);
  }

  if (ctx.dryRun) {
    ctx.log(`Dry run: would open ${url.href}, take the text of "${CONTENT_SELECTOR}" and add it as ${chapterPath}.`);
    return;
  }

  const browser = await ctx.chrome.launch({ headless: true });
  try {
    const page = await browser.newPage();
    await page.goto(url.href);
    const title = (await page.title()) || url.href;
    const text = (await page.text(CONTENT_SELECTOR)) ?? "";

    // One paragraph for each line of text that is not blank.
    const paragraphs = text
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter((line) => line.length > 0)
      .map((line) => `    <p>${escapeXml(line)}</p>`)
      .join("\n");

    const xhtml = `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <head>
    <title>${escapeXml(title)}</title>
  </head>
  <body>
    <h1>${escapeXml(title)}</h1>
${paragraphs}
  </body>
</html>
`;

    epub.addChapter(chapterPath, xhtml);
    ctx.log(`Added "${title}" as ${chapterPath} (${paragraphs.split("\n").length} paragraphs).`);
  } finally {
    // Closes the Chrome this run started, even when the page could not be read.
    await browser.close();
  }
});
