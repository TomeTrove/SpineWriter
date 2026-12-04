// Run with: node --test tests/format-prettier.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { formatText, spaceParagraphs } from "../src/lib/format/format.ts";
import { languageForPath, parserFor } from "../src/lib/format/languages.ts";
import { DEFAULT_FORMAT, type FormatOptions } from "../src/lib/format/options.ts";

const opts = (extra: Partial<FormatOptions> = {}): FormatOptions => ({ ...DEFAULT_FORMAT, ...extra });

function must(result: { text: string } | { error: string }): string {
  if ("error" in result) throw new Error(result.error);
  return result.text;
}

const XHTML = `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Ch</title><link rel="stylesheet" href="../style.css"/></head><body><h1>Chapter 1</h1><p>Text <br/> more</p></body></html>
`;

test("file extensions map to languages and parsers", () => {
  assert.equal(languageForPath("OEBPS/text/ch1.xhtml"), "xhtml");
  assert.equal(languageForPath("OEBPS/content.opf"), "xml");
  assert.equal(languageForPath("OEBPS/toc.ncx"), "xml");
  assert.equal(languageForPath("OEBPS/style.css"), "css");
  assert.equal(languageForPath("book.epub"), null);
  assert.equal(parserFor("x.xhtml", "xhtml"), "xml");
  assert.equal(parserFor("x.ts", "javascript"), "typescript");
});

test("XHTML is formatted as XML: self-closing tags and the declaration are kept", async () => {
  const out = must(await formatText(XHTML, "OEBPS/text/ch1.xhtml", "xhtml", opts()));
  assert.match(out, /^<\?xml version="1\.0" encoding="utf-8" \?>/);
  assert.match(out, /<br \/>/);
  assert.match(out, /xmlns="http:\/\/www\.w3\.org\/1999\/xhtml"/);
});

test("XHTML closing tags stay on the same line as their text", async () => {
  const src = `<html xmlns="http://www.w3.org/1999/xhtml"><body><p>Some text here.</p><p>Short <em>one</em> here.</p></body></html>`;
  const out = must(await formatText(src, "c.xhtml", "xhtml", opts()));
  assert.doesNotMatch(out, /<p\s*\n\s*>/, "no tag is broken before its >");
  assert.match(out, /<p>Some text here\.<\/p>/, "plain text stays on one line with its tags");
});

test("pre, textarea and script contents are kept exactly", async () => {
  const src = `<html xmlns="http://www.w3.org/1999/xhtml"><body><pre>  keep   this\n    as is</pre><script>if (a  <  b) {}</script></body></html>`;
  const out = must(await formatText(src, "c.xhtml", "xhtml", opts()));
  assert.match(out, /<pre>  keep   this\n    as is<\/pre>/);
  assert.match(out, /<script>if \(a  <  b\) \{\}<\/script>/);
});

test("formatting is idempotent for every language", async () => {
  const samples: [string, string, "xhtml" | "css" | "json" | "markdown" | "javascript" | "yaml"][] = [
    ["OEBPS/text/ch1.xhtml", XHTML, "xhtml"],
    ["style.css", "body{margin:0;color:red}\n", "css"],
    ["data.json", '{"a":1,"b":[1,2]}', "json"],
    ["notes.md", "# Title\n\nSome   text.\n", "markdown"],
    ["app.ts", "const x:number=1\n", "javascript"],
    ["config.yaml", "a:   1\nb:    [1,2]\n", "yaml"],
  ];
  for (const [path, text, lang] of samples) {
    const once = must(await formatText(text, path, lang, opts()));
    const twice = must(await formatText(once, path, lang, opts()));
    assert.equal(twice, once, `${path} changed on the second format`);
  }
});

test("print width and tab settings change the result", async () => {
  const css = "a{color:red;background:blue;margin:0 auto;padding:1px 2px 3px 4px;border:0}\n";
  const wide = must(await formatText(css, "a.css", "css", opts({ printWidth: 200 })));
  const narrow = must(await formatText(css, "a.css", "css", opts({ printWidth: 20 })));
  assert.notEqual(wide, narrow);
  const tabs = must(await formatText("a{color:red}\n", "a.css", "css", opts({ useTabs: true })));
  assert.match(tabs, /\n\tcolor: red;/);
});

test("insert final newline can be turned off", async () => {
  const out = must(await formatText("{}", "d.json", "json", opts({ insertFinalNewline: false })));
  assert.equal(out.endsWith("\n"), false);
});

test("invalid input reports an error instead of throwing", async () => {
  const result = await formatText("<a><b></a>", "bad.xhtml", "xhtml", opts());
  assert.ok("error" in result);
});

test("sibling paragraphs get a blank line between them", () => {
  assert.equal(spaceParagraphs("<body>\n  <p>One.</p>\n  <p>Two.</p>\n</body>"), "<body>\n  <p>One.</p>\n\n  <p>Two.</p>\n</body>");
});

test("a wrapped paragraph is followed by a blank line too", () => {
  const src = "  <p>A long paragraph that\n    wraps here.</p>\n  <p>Next.</p>";
  assert.equal(spaceParagraphs(src), "  <p>A long paragraph that\n    wraps here.</p>\n\n  <p>Next.</p>");
});

test("a blank line that is already there is not doubled, and running it twice changes nothing", () => {
  const src = "  <p>One.</p>\n\n  <p>Two.</p>";
  assert.equal(spaceParagraphs(src), src);
  const once = spaceParagraphs("  <p>One.</p>\n  <p>Two.</p>");
  assert.equal(spaceParagraphs(once), once);
});

test("paragraphs at different indentation, and paragraphs separated by another element, get no blank line", () => {
  const nested = "<p>Outer</p>\n  <p>Inner</p>";
  assert.equal(spaceParagraphs(nested), nested);
  const heading = "  <p>One.</p>\n  <h2>Title</h2>\n  <p>Two.</p>";
  assert.equal(spaceParagraphs(heading), heading);
});

test("CRLF files keep their line endings", () => {
  assert.equal(spaceParagraphs("<p>A</p>\r\n<p>B</p>"), "<p>A</p>\r\n\r\n<p>B</p>");
});

test("XHTML paragraphs get a blank line when the option is on, and not when it is off", async () => {
  const src = `<html xmlns="http://www.w3.org/1999/xhtml"><body><p>One.</p><p>Two.</p></body></html>`;
  const on = must(await formatText(src, "c.xhtml", "xhtml", opts({ blankLineBetweenParagraphs: true })));
  assert.match(on, /<\/p>\n\n\s*<p>Two\./);
  const off = must(await formatText(src, "c.xhtml", "xhtml", opts({ blankLineBetweenParagraphs: false })));
  assert.doesNotMatch(off, /<\/p>\n\n/);
});

test("paragraphs inside pre are kept exactly", async () => {
  const src = `<html xmlns="http://www.w3.org/1999/xhtml"><body><pre><p>a</p>\n<p>b</p></pre><p>x</p><p>y</p></body></html>`;
  const out = must(await formatText(src, "c.xhtml", "xhtml", opts()));
  assert.match(out, /<pre><p>a<\/p>\n<p>b<\/p><\/pre>/);
});
