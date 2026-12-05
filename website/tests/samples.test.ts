// Checks the sample EPUBs in public/samples: structure, language and layout, and that none of them carries
// licence or copyright wording (the page says they are free to use). Run with the other website tests.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { SAMPLES } from "../lib/samples.ts";

const DIR = path.join(import.meta.dirname, "..", "public", "samples");

/** Every entry of a ZIP file, by name, in the order they are stored. */
function readZip(file: string): { name: string; data: Buffer; stored: boolean }[] {
  const buf = fs.readFileSync(file);
  let end = buf.length - 22;
  while (end >= 0 && buf.readUInt32LE(end) !== 0x06054b50) end--;
  const count = buf.readUInt16LE(end + 10);
  let at = buf.readUInt32LE(end + 16);
  const out: { name: string; data: Buffer; stored: boolean }[] = [];
  for (let i = 0; i < count; i++) {
    const method = buf.readUInt16LE(at + 10);
    const size = buf.readUInt32LE(at + 20);
    const nameLen = buf.readUInt16LE(at + 28);
    const extraLen = buf.readUInt16LE(at + 30);
    const commentLen = buf.readUInt16LE(at + 32);
    const local = buf.readUInt32LE(at + 42);
    const name = buf.subarray(at + 46, at + 46 + nameLen).toString("utf8");
    const localNameLen = buf.readUInt16LE(local + 26);
    const localExtraLen = buf.readUInt16LE(local + 28);
    const start = local + 30 + localNameLen + localExtraLen;
    const raw = buf.subarray(start, start + size);
    out.push({ name, data: method === 0 ? raw : zlib.inflateRawSync(raw), stored: method === 0 });
    at += 46 + nameLen + extraLen + commentLen;
  }
  return out;
}

const published = SAMPLES.filter((s) => s.file !== null);

test("every sample with a file has an EPUB and a thumbnail", () => {
  for (const sample of published) {
    assert.ok(fs.existsSync(path.join(DIR, sample.file!)), `${sample.file} is missing`);
    if (sample.thumb) assert.ok(fs.existsSync(path.join(DIR, "thumbs", sample.thumb)), `${sample.thumb} is missing`);
  }
});

test("coming-soon samples have no file and no download", () => {
  for (const sample of SAMPLES.filter((s) => s.file === null)) {
    assert.equal(sample.file, null);
    assert.ok(sample.comingSoon, `${sample.slug} should say it is coming soon`);
  }
});

for (const sample of published) {
  test(`${sample.file} is a valid EPUB`, () => {
    const entries = readZip(path.join(DIR, sample.file!));
    assert.equal(entries[0].name, "mimetype", "mimetype comes first");
    assert.equal(entries[0].stored, true, "mimetype is stored, not compressed");
    assert.equal(entries[0].data.toString(), "application/epub+zip");
    const container = entries.find((e) => e.name === "META-INF/container.xml");
    assert.ok(container, "has a container");
    const opfPath = /full-path="([^"]+)"/.exec(container!.data.toString())?.[1];
    assert.ok(opfPath, "the container names a package file");
    const names = new Set(entries.map((e) => e.name));
    assert.ok(names.has(opfPath!), "the package file exists");
    const opf = entries.find((e) => e.name === opfPath)!.data.toString();
    for (const href of [...opf.matchAll(/<item [^>]*href="([^"]+)"/g)].map((m) => m[1])) {
      const dir = path.posix.dirname(opfPath!);
      assert.ok(names.has(path.posix.join(dir, href)), `manifest item ${href} exists`);
    }
    assert.match(opf, new RegExp(`<dc:language>${sample.slug === "the-lantern-ar" ? "ar" : "en"}</dc:language>`));
    assert.match(opf, /<dc:title>[^<]+<\/dc:title>/);
    assert.match(opf, /properties="cover-image"/, "has a cover");
  });

  test(`${sample.file} carries no licence or copyright wording`, () => {
    const entries = readZip(path.join(DIR, sample.file!));
    const text = entries.filter((e) => /\.(xhtml|opf|ncx|css|svg)$/.test(e.name)).map((e) => e.data.toString("utf8")).join("\n");
    assert.doesNotMatch(text, /<dc:rights>/, "no rights element");
    assert.doesNotMatch(text, /licen[cs]e|copyright|creative commons|all rights reserved|©/i);
  });
}

test("the novel has ten chapters in its contents", () => {
  const entries = readZip(path.join(DIR, "the-lantern-keeper.epub"));
  const nav = entries.find((e) => e.name === "OEBPS/nav.xhtml")!.data.toString();
  const chapters = nav.match(/<nav epub:type="toc">[\s\S]*?<\/nav>/)![0].match(/<li>/g)!.length;
  assert.equal(chapters, 10);
});

test("the webtoon has three episodes", () => {
  const entries = readZip(path.join(DIR, "the-lamp-cat.epub"));
  const nav = entries.find((e) => e.name === "OEBPS/nav.xhtml")!.data.toString();
  assert.equal(nav.match(/<nav epub:type="toc">[\s\S]*?<\/nav>/)![0].match(/<li>/g)!.length, 3);
});

test("the manga and picture book are fixed layout, and the manga and Arabic story read right to left", () => {
  const manga = readZip(path.join(DIR, "the-paper-boat.epub")).find((e) => e.name === "OEBPS/content.opf")!.data.toString();
  assert.match(manga, /rendition:layout">pre-paginated/);
  assert.match(manga, /page-progression-direction="rtl"/);
  const picture = readZip(path.join(DIR, "pip-and-the-moon.epub")).find((e) => e.name === "OEBPS/content.opf")!.data.toString();
  assert.match(picture, /rendition:layout">pre-paginated/);
  const arabic = readZip(path.join(DIR, "the-lantern-ar.epub")).find((e) => e.name === "OEBPS/content.opf")!.data.toString();
  assert.match(arabic, /page-progression-direction="rtl"/);
});
