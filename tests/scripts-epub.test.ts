// Run with: node --test tests/scripts-epub.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { Epub } from "../src/lib/scripts/epub.ts";

const OPF = `<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:uuid:1</dc:identifier><dc:title>Book</dc:title></metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
  </manifest>
  <spine toc="ncx"></spine>
</package>`;

const NAV = `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
  <body><nav epub:type="toc"><ol>
  </ol></nav></body>
</html>`;

const NCX = `<?xml version="1.0" encoding="utf-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <navMap>
  </navMap>
</ncx>`;

/** A fake app: serves the three package files and keeps stashed bytes under a fake folder. */
function fakeHost() {
  const files: Record<string, string> = { "OEBPS/content.opf": OPF, "OEBPS/nav.xhtml": NAV, "OEBPS/toc.ncx": NCX };
  const stashed: string[] = [];
  return {
    files,
    stashed,
    host: {
      readText: async (path: string) => {
        if (!(path in files)) throw new Error(`no ${path}`);
        return files[path];
      },
      readBinary: async () => new Uint8Array(),
      stash: async (_bytes: Uint8Array, name: string) => {
        stashed.push(name);
        return `/cache/${name}`;
      },
      log: () => {},
      progress: () => {},
    },
  };
}

const layout = { opfPath: "OEBPS/content.opf", entries: ["OEBPS/content.opf", "OEBPS/nav.xhtml", "OEBPS/toc.ncx"] };

test("a chapter with a title is listed in the nav document and the NCX", async () => {
  const { host } = fakeHost();
  const book = await Epub.open(host, layout);
  book.addChapter("OEBPS/text/c1.xhtml", "<html/>", "Chapter One");
  const out = await book.changes();
  assert.ok(out["OEBPS/nav.xhtml"].includes(`<a href="text/c1.xhtml">Chapter One</a>`));
  assert.ok(out["OEBPS/toc.ncx"].includes(`<content src="text/c1.xhtml"/>`));
  assert.ok(out["OEBPS/toc.ncx"].includes(`playOrder="1"`));
});

test("a chapter without a title does not touch the table of contents", async () => {
  const { host } = fakeHost();
  const book = await Epub.open(host, layout);
  book.addChapter("OEBPS/text/c1.xhtml", "<html/>");
  const out = await book.changes();
  assert.equal(out["OEBPS/nav.xhtml"], undefined);
  assert.equal(out["OEBPS/toc.ncx"], undefined);
});

test("titles are escaped in the table of contents", async () => {
  const { host } = fakeHost();
  const book = await Epub.open(host, layout);
  book.addChapter("OEBPS/text/c1.xhtml", "<html/>", "Ideas & <Notes>");
  const out = await book.changes();
  assert.ok(out["OEBPS/nav.xhtml"].includes("Ideas &amp; &lt;Notes&gt;"));
});

test("an image is stashed, listed in the manifest, and marked as the cover", async () => {
  const { host, stashed } = fakeHost();
  const book = await Epub.open(host, layout);
  await book.addImage("OEBPS/images/cover.jpg", new Uint8Array([1, 2, 3]), { cover: true });
  assert.deepEqual(stashed, ["cover.jpg"]);
  assert.deepEqual(book.binaryChanges(), { "OEBPS/images/cover.jpg": "/cache/cover.jpg" });
  const out = await book.changes();
  assert.ok(out["OEBPS/content.opf"].includes(`media-type="image/jpeg" properties="cover-image"`));
  assert.ok(out["OEBPS/content.opf"].includes(`<meta name="cover"`));
});

test("only image files can be added, and a path can be used once", async () => {
  const { host } = fakeHost();
  const book = await Epub.open(host, layout);
  await assert.rejects(book.addImage("OEBPS/images/notes.txt", new Uint8Array()), /not an image file/);
  await book.addImage("OEBPS/images/p1.png", new Uint8Array([1]));
  await assert.rejects(book.addImage("OEBPS/images/p1.png", new Uint8Array([1])), /already in the book/);
});

/** Mirrors what the app does with a batch of changes: each file takes the new text. */
function applyBatch(files: Record<string, string>, changes: Record<string, string>): void {
  Object.assign(files, changes);
}

const C1 = "OEBPS/text/c1.xhtml";
const C2 = "OEBPS/text/c2.xhtml";

test("a checkpoint returns the changes so far, and the next one only what is new", async () => {
  const { files, host } = fakeHost();
  const book = await Epub.open(host, layout);
  book.addChapter(C1, "<html/>", "Chapter One");
  const first = await book.pendingChanges();
  assert.ok(first.changes[C1]);
  assert.ok(first.changes["OEBPS/nav.xhtml"]);
  assert.ok(first.changes["OEBPS/content.opf"]);
  applyBatch(files, first.changes);
  book.markApplied();

  const second = await book.pendingChanges();
  assert.deepEqual(second.changes, {});
  assert.deepEqual(second.binary, {});
});

test("a later batch holds only the new chapter, and the table of contents is not repeated", async () => {
  const { files, host } = fakeHost();
  const book = await Epub.open(host, layout);
  book.addChapter(C1, "<html/>", "Chapter One");
  applyBatch(files, (await book.pendingChanges()).changes);
  book.markApplied();

  book.addChapter(C2, "<html/>", "Chapter Two");
  const next = await book.pendingChanges();
  assert.ok(next.changes[C2]);
  assert.equal(next.changes[C1], undefined);
  applyBatch(files, next.changes);
  book.markApplied();

  assert.equal(files["OEBPS/nav.xhtml"].split("Chapter One").length - 1, 1);
  assert.equal(files["OEBPS/nav.xhtml"].split("Chapter Two").length - 1, 1);
  assert.equal(files["OEBPS/toc.ncx"].split("Chapter One").length - 1, 1);
  assert.equal(files["OEBPS/toc.ncx"].split("Chapter Two").length - 1, 1);
});

test("the package file is sent again only when it changes after a checkpoint", async () => {
  const { files, host } = fakeHost();
  const book = await Epub.open(host, layout);
  book.addChapter(C1, "<html/>");
  applyBatch(files, (await book.pendingChanges()).changes);
  book.markApplied();

  book.setMeta("publisher", "Me");
  const edited = await book.pendingChanges();
  assert.ok(edited.changes["OEBPS/content.opf"].includes("<dc:publisher>Me</dc:publisher>"));
  assert.equal(edited.changes[C1], undefined);
});

test("the batches together make the same changes as one batch", async () => {
  const whole = await Epub.open(fakeHost().host, layout);
  whole.addChapter(C1, "<html/>", "Chapter One");
  whole.addChapter(C2, "<html/>", "Chapter Two");
  const single = await whole.pendingChanges();

  const { files, host } = fakeHost();
  const book = await Epub.open(host, layout);
  book.addChapter(C1, "<html/>", "Chapter One");
  const one = await book.pendingChanges();
  applyBatch(files, one.changes);
  book.markApplied();
  book.addChapter(C2, "<html/>", "Chapter Two");
  const two = await book.pendingChanges();

  // The batches indent the inserted table-of-contents lines differently, so compare without whitespace.
  const squash = (changes: Record<string, string>) =>
    Object.fromEntries(Object.entries(changes).map(([path, text]) => [path, text.replace(/\s+/g, " ")]));
  assert.deepEqual(squash({ ...one.changes, ...two.changes }), squash(single.changes));
});

test("an image is reported in one batch only", async () => {
  const { host } = fakeHost();
  const book = await Epub.open(host, layout);
  await book.addImage("OEBPS/images/p1.png", new Uint8Array([1]));
  const first = await book.pendingChanges();
  assert.deepEqual(Object.keys(first.binary), ["OEBPS/images/p1.png"]);
  book.markApplied();

  const second = await book.pendingChanges();
  assert.deepEqual(second.binary, {});
  await assert.rejects(book.addImage("OEBPS/images/p1.png", new Uint8Array([1])), /already in the book/);
});

test("a chapter edited after a checkpoint is reported once", async () => {
  const { files, host } = fakeHost();
  const book = await Epub.open(host, layout);
  book.addChapter(C1, "<html><body><p>one</p></body></html>");
  applyBatch(files, (await book.pendingChanges()).changes);
  book.markApplied();

  const chapter = book.chapters().find((c) => c.path === C1);
  assert.ok(chapter);
  const $ = await chapter.dom();
  $("p").text("two");
  const edited = await book.pendingChanges();
  assert.ok(edited.changes[C1].includes("two"));
  applyBatch(files, edited.changes);
  book.markApplied();

  assert.deepEqual((await book.pendingChanges()).changes, {});
});
