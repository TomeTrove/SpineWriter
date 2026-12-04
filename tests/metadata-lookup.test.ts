// Run with: node --test tests/metadata-lookup.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { applyRows, diffMetadata, freeCoverName, sniffImageExt, type FieldKey } from "../src/lib/metadata/lookup.ts";
import type { FoundBook, Metadata } from "../src/lib/api.ts";

const BLANK: Metadata = {
  title: "",
  creators: [],
  language: "",
  publisher: "",
  description: "",
  date: "",
  subjects: [],
  rights: "",
  series: "",
  series_index: "",
  collections: [],
  contributors: [],
  identifier: "urn:uuid:1",
  isbn: "",
  links: [],
  sources: [],
};

const FOUND: FoundBook = {
  source: "Open Library",
  id: "/works/OL1W",
  title: "Dune",
  authors: ["Frank Herbert"],
  publisher: "Ace",
  date: "1965",
  language: "en",
  description: "Desert planets.",
  subjects: ["Science fiction", "Desert planets"],
  isbn: "9780441172719",
  link: "https://openlibrary.org/works/OL1W",
  cover_url: "",
};

const rowKeys = (rows: { key: FieldKey }[]) => rows.map((r) => r.key);

test("an empty book gets every found field, ticked", () => {
  const rows = diffMetadata(BLANK, FOUND);
  assert.deepEqual(rowKeys(rows), ["title", "authors", "publisher", "date", "language", "description", "isbn", "subjects", "link"]);
  assert.ok(rows.every((r) => r.ticked), "nothing is lost by ticking them all");
});

test("a field the book already has with another value starts unticked", () => {
  const book = { ...BLANK, title: "Dune (old scan)", publisher: "Chilton" };
  const rows = diffMetadata(book, FOUND);
  assert.equal(rows.find((r) => r.key === "title")?.ticked, false);
  assert.equal(rows.find((r) => r.key === "publisher")?.ticked, false);
  assert.equal(rows.find((r) => r.key === "authors")?.ticked, true, "an empty field is still ticked");
});

test("a value that is the same, ignoring case and ends, gives no row", () => {
  const book = { ...BLANK, title: "  dune ", creators: ["frank herbert"], isbn: "978-0-441-17271-9" };
  const keys = rowKeys(diffMetadata(book, FOUND));
  assert.ok(!keys.includes("title"));
  assert.ok(!keys.includes("authors"));
  assert.ok(!keys.includes("isbn"), "ISBNs compare without hyphens");
});

test("subjects are only ever added, and the ones the book has are not listed again", () => {
  const book = { ...BLANK, subjects: [{ label: "science fiction", authority: "", term: "" }] };
  const row = diffMetadata(book, FOUND).find((r) => r.key === "subjects");
  assert.equal(row?.found, "Desert planets");
  assert.equal(row?.ticked, true);
  const applied = applyRows(book, FOUND, new Set<FieldKey>(["subjects"]));
  assert.deepEqual(
    applied.subjects.map((s) => s.label),
    ["science fiction", "Desert planets"],
  );
});

test("the web link is added once, and only when it is not there", () => {
  const rows = diffMetadata(BLANK, FOUND);
  assert.ok(rows.some((r) => r.key === "link"));
  const linked = { ...BLANK, links: ["https://openlibrary.org/works/OL1W"] };
  assert.ok(!diffMetadata(linked, FOUND).some((r) => r.key === "link"));
  const applied = applyRows(linked, FOUND, new Set<FieldKey>(["link"]));
  assert.equal(applied.links.length, 1);
});

test("applying ticks writes only those fields and keeps everything else", () => {
  const book = { ...BLANK, title: "Old", publisher: "Chilton", contributors: [{ name: "Nora", role: "nrt" }], series: "Saga" };
  const applied = applyRows(book, FOUND, new Set<FieldKey>(["title", "authors"]));
  assert.equal(applied.title, "Dune");
  assert.deepEqual(applied.creators, ["Frank Herbert"]);
  assert.equal(applied.publisher, "Chilton", "an unticked field is untouched");
  assert.deepEqual(applied.contributors, [{ name: "Nora", role: "nrt" }], "other contributors stay");
  assert.equal(applied.series, "Saga");
  assert.equal(applied.identifier, "urn:uuid:1");
});

test("applying with nothing ticked changes nothing", () => {
  assert.deepEqual(applyRows(BLANK, FOUND, new Set()), BLANK);
});

test("image types are recognised from their first bytes", () => {
  assert.equal(sniffImageExt(new Uint8Array([0xff, 0xd8, 0xff, 0xe0])), "jpg");
  assert.equal(sniffImageExt(new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d])), "png");
  assert.equal(sniffImageExt(new TextEncoder().encode("GIF89a")), "gif");
  assert.equal(sniffImageExt(new TextEncoder().encode("RIFF\0\0\0\0WEBPVP8 ")), "webp");
  assert.equal(sniffImageExt(new TextEncoder().encode("<html>")), null);
  assert.equal(sniffImageExt(new Uint8Array()), null);
});

test("a cover name never replaces a file that is already in the book", () => {
  assert.equal(freeCoverName(["OEBPS/text/c1.xhtml"], "jpg"), "cover-online.jpg");
  assert.equal(freeCoverName(["OEBPS/images/cover-online.jpg"], "jpg"), "cover-online-2.jpg");
  assert.equal(freeCoverName(["OEBPS/images/cover-online.jpg", "OEBPS/images/cover-online-2.jpg"], "jpg"), "cover-online-3.jpg");
  assert.equal(freeCoverName(["OEBPS/images/cover-online.png"], "jpg"), "cover-online.jpg", "another type does not clash");
});
