// Run with: node --test tests/reader-settings.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_READER, DEFAULTS, fromJson, toJson } from "../src/lib/format/options.ts";

test("reader appearance defaults to the book's own look", () => {
  assert.deepEqual(DEFAULTS.reader, DEFAULT_READER);
  assert.deepEqual(fromJson({}).reader, DEFAULT_READER);
});

test("reader appearance survives a round trip through settings.json", () => {
  const reader = {
    theme: "sepia",
    font: "sans",
    textSize: 130,
    lineSpacing: 1.6,
    width: "medium",
    align: "justify",
    margins: "small",
  };
  const written = JSON.parse(JSON.stringify(toJson({ ...DEFAULTS, reader } as never)));
  assert.deepEqual(fromJson(written).reader, reader);
});

test("bad reader values fall back to their defaults, one by one", () => {
  const read = fromJson({
    reader: { theme: "neon", font: "serif", textSize: 999, lineSpacing: 3, width: "wide", align: "center" },
  }).reader;
  assert.equal(read.theme, DEFAULT_READER.theme);
  assert.equal(read.font, "serif", "a valid value is kept");
  assert.equal(read.textSize, DEFAULT_READER.textSize, "a size out of range is refused");
  assert.equal(read.lineSpacing, DEFAULT_READER.lineSpacing);
  assert.equal(read.width, "wide");
  assert.equal(read.align, DEFAULT_READER.align);
});

test("margins are read from settings.json, and a bad value keeps the default", () => {
  assert.equal(fromJson({ reader: { margins: "large" } }).reader.margins, "large");
  assert.equal(fromJson({ reader: { margins: "huge" } }).reader.margins, DEFAULT_READER.margins);
});

test("a reader section that is not an object gives the defaults", () => {
  assert.deepEqual(fromJson({ reader: "sepia" }).reader, DEFAULT_READER);
  assert.deepEqual(fromJson({ reader: null }).reader, DEFAULT_READER);
});
