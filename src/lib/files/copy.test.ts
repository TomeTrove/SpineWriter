// Unit tests for the copy helpers: names for copies and the package file's reading order.
// Run with: node --test src/lib/files/copy.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { freeCopyName, freeFolderCopy, pastedName, splitName } from "./paths.ts";
import { addItemAfter, spinePaths } from "./opf.ts";

const none = { has: () => false };
const taken = (...paths: string[]) => new Set(paths);

test("a copy name keeps the extension and gets a number when the name is taken", () => {
  assert.equal(freeCopyName("chapter-1.xhtml", "text", none), "text/chapter-1-copy.xhtml");
  assert.equal(freeCopyName("chapter-1.xhtml", "text", taken("text/chapter-1-copy.xhtml")), "text/chapter-1-copy-2.xhtml");
  assert.equal(freeCopyName("chapter-1.xhtml", "text", taken("text/chapter-1-copy.xhtml", "text/chapter-1-copy-2.xhtml")), "text/chapter-1-copy-3.xhtml");
});

test("names without an extension, dotfiles and double extensions", () => {
  assert.equal(freeCopyName("README", "", none), "README-copy");
  assert.equal(freeCopyName(".hidden", "", none), ".hidden-copy");
  assert.equal(freeCopyName("archive.tar.gz", "", none), "archive.tar-copy.gz");
  assert.deepEqual(splitName("cover.jpg"), { stem: "cover", ext: ".jpg" });
});

test("a pasted file keeps its name when the name is free, otherwise it becomes a copy", () => {
  assert.equal(pastedName("OEBPS/style.css", "text", none), "text/style.css");
  assert.equal(pastedName("OEBPS/style.css", "text", taken("text/style.css")), "text/style-copy.css");
});

test("a folder copy is named beside the folder", () => {
  assert.equal(freeFolderCopy("images", "", none), "images-copy");
  assert.equal(freeFolderCopy("OEBPS/images", "OEBPS", taken("OEBPS/images-copy")), "OEBPS/images-copy-2");
});

const OPF = `<?xml version="1.0"?>
<package version="3.0">
  <manifest>
    <item id="c1" href="text/one.xhtml" media-type="application/xhtml+xml"/>
    <item id="c2" href="text/two.xhtml" media-type="application/xhtml+xml"/>
    <item id="img" href="images/a.png" media-type="image/png"/>
  </manifest>
  <spine>
    <itemref idref="c1"/>
    <itemref idref="c2"/>
  </spine>
</package>
`;

test("a copied chapter goes into the reading order right after its original", () => {
  const out = addItemAfter(OPF, "OEBPS/content.opf", { id: "one-copy", path: "OEBPS/text/one-copy.xhtml", mediaType: "application/xhtml+xml" }, { spine: true, afterPath: "OEBPS/text/one.xhtml" });
  assert.deepEqual(spinePaths(out, "OEBPS/content.opf"), ["OEBPS/text/one.xhtml", "OEBPS/text/one-copy.xhtml", "OEBPS/text/two.xhtml"]);
  assert.match(out, /<item id="one-copy" href="text\/one-copy\.xhtml" media-type="application\/xhtml\+xml"\/>/);
});

test("a copied image is in the manifest only", () => {
  const out = addItemAfter(OPF, "OEBPS/content.opf", { id: "a-copy", path: "OEBPS/images/a-copy.png", mediaType: "image/png" }, { spine: false, afterPath: "OEBPS/images/a.png" });
  assert.deepEqual(spinePaths(out, "OEBPS/content.opf"), ["OEBPS/text/one.xhtml", "OEBPS/text/two.xhtml"]);
  assert.match(out, /id="a-copy"/);
});

test("a chapter whose original is not in the reading order goes at the end", () => {
  const out = addItemAfter(OPF, "OEBPS/content.opf", { id: "new", path: "OEBPS/text/new.xhtml", mediaType: "application/xhtml+xml" }, { spine: true, afterPath: "OEBPS/images/a.png" });
  assert.deepEqual(spinePaths(out, "OEBPS/content.opf").slice(-1), ["OEBPS/text/new.xhtml"]);
});

// Links in a copied file: they must still reach the right file, or the copy's copy.
import { rewriteRefs } from "./refs.ts";

const chapter = `<html><body><img src="../images/a.png"/><a href="two.xhtml">next</a></body></html>`;
const copyOfA = (target: string) => (t: string) => (t === "OEBPS/images/a.png" ? "OEBPS/images/a-copy.png" : null);

test("a copy in another folder keeps its links to files that did not move, and follows the files that were copied", () => {
  const out = rewriteRefs(chapter, { oldPath: "OEBPS/text/one.xhtml", newPath: "OEBPS/misc/one-copy.xhtml" }, copyOfA("a"));
  assert.match(out, /src="\.\.\/images\/a-copy\.png"/);
  assert.match(out, /href="\.\.\/text\/two\.xhtml"/);
});

test("a copy in the same folder keeps every link", () => {
  const out = rewriteRefs(chapter, { oldPath: "OEBPS/text/one.xhtml", newPath: "OEBPS/text/one-copy.xhtml" }, () => null);
  assert.equal(out, chapter);
});
