// Run with: node --test tests/toc.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { parseNavDocument, parseNcx, readToc } from "../src/lib/reader/toc.ts";
import { tocSource } from "../src/lib/files/opf.ts";

const NAV = `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<body>
  <nav epub:type="landmarks"><ol><li><a href="cover.xhtml">Cover</a></li></ol></nav>
  <nav epub:type="toc">
    <ol>
      <li><span>Part One</span>
        <ol>
          <li><a href="../text/ch1.xhtml">  The   Start </a></li>
          <li><a href="../text/ch2.xhtml#s2">Middle</a></li>
        </ol>
      </li>
      <li><a href="text/ch3.xhtml">End</a></li>
    </ol>
  </nav>
</body>
</html>`;

test("an EPUB 3 nav is read with nesting, fragments and cleaned titles", () => {
  const toc = parseNavDocument(NAV, "OEBPS/nav/nav.xhtml");
  assert.equal(toc.length, 2);
  assert.equal(toc[0].title, "Part One");
  assert.equal(toc[0].path, "", "a heading with no link has no file");
  assert.equal(toc[0].children.length, 2);
  assert.equal(toc[0].children[0].title, "The Start");
  assert.equal(toc[0].children[0].path, "OEBPS/text/ch1.xhtml", "relative to the nav's folder");
  assert.equal(toc[0].children[1].href, "../text/ch2.xhtml#s2", "the href keeps its fragment");
  assert.equal(toc[0].children[1].path, "OEBPS/text/ch2.xhtml", "the path does not");
  assert.equal(toc[1].path, "OEBPS/nav/text/ch3.xhtml");
});

test("the toc nav is used, not the landmarks nav", () => {
  const toc = parseNavDocument(NAV, "OEBPS/nav.xhtml");
  assert.ok(toc.every((e) => e.title !== "Cover"));
});

const NCX = `<?xml version="1.0" encoding="utf-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <navMap>
    <navPoint id="p1" playOrder="1">
      <navLabel><text>Chapter 1</text></navLabel>
      <content src="text/ch1.xhtml"/>
      <navPoint id="p1a" playOrder="2">
        <navLabel><text>Section</text></navLabel>
        <content src="text/ch1.xhtml#sec"/>
      </navPoint>
    </navPoint>
  </navMap>
</ncx>`;

test("an EPUB 2 NCX is read with nested navPoints", () => {
  const toc = parseNcx(NCX, "OEBPS/toc.ncx");
  assert.equal(toc.length, 1);
  assert.equal(toc[0].title, "Chapter 1");
  assert.equal(toc[0].path, "OEBPS/text/ch1.xhtml");
  assert.equal(toc[0].children[0].href, "text/ch1.xhtml#sec");
  assert.equal(toc[0].children[0].path, "OEBPS/text/ch1.xhtml");
});

const OPF_EPUB3 = `<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
  </manifest>
  <spine toc="ncx"><itemref idref="nav"/></spine>
</package>`;

const OPF_EPUB2 = `<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <manifest>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
  </manifest>
  <spine toc="ncx"><itemref idref="ch1"/></spine>
</package>`;

test("the nav is preferred over the NCX when a book has both", () => {
  assert.deepEqual(tocSource(OPF_EPUB3, "OEBPS/content.opf"), { kind: "nav", path: "OEBPS/nav.xhtml" });
});

test("an EPUB 2 book uses the NCX named by the spine", () => {
  assert.deepEqual(tocSource(OPF_EPUB2, "OEBPS/content.opf"), { kind: "ncx", path: "OEBPS/toc.ncx" });
});

test("a book with neither has no table of contents", () => {
  const opf = `<package><manifest><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c"/></spine></package>`;
  assert.equal(tocSource(opf, "OEBPS/content.opf"), undefined);
});

test("readToc reads the nav through the given reader", async () => {
  const seen: string[] = [];
  const toc = await readToc(OPF_EPUB3, "OEBPS/content.opf", async (path) => {
    seen.push(path);
    return NAV;
  });
  assert.deepEqual(seen, ["OEBPS/nav.xhtml"]);
  assert.equal(toc[0].title, "Part One");
});

test("readToc returns an empty list when the file cannot be read, and never throws", async () => {
  const toc = await readToc(OPF_EPUB3, "OEBPS/content.opf", async () => {
    throw new Error("missing");
  });
  assert.deepEqual(toc, []);
  assert.deepEqual(await readToc(`<package><spine/></package>`, "content.opf", async () => ""), []);
});
