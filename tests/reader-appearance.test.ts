// Run with: node --test tests/reader-appearance.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { appearanceCss } from "../src/lib/reader/appearance.ts";
import { DEFAULT_READER, type ReaderSettings } from "../src/lib/format/options.ts";

const set = (extra: Partial<ReaderSettings>): ReaderSettings => ({ ...DEFAULT_READER, ...extra });

test("book defaults add no CSS, so the book keeps its own look", () => {
  assert.equal(appearanceCss(DEFAULT_READER), "");
});

test("a dark theme sets the page and text colours and the link colour", () => {
  const css = appearanceCss(set({ theme: "dark" }));
  assert.match(css, /html\{background-color:#1e1e1e !important\}/);
  assert.match(css, /html \*\{color:#d4d4d4 !important/);
  assert.match(css, /html a\{color:#6fb3ff !important\}/);
});

test("a font, line spacing, size, width and alignment each add their own rule", () => {
  const css = appearanceCss(
    set({ font: "serif", lineSpacing: 1.8, textSize: 120, width: "narrow", align: "justify" }),
  );
  assert.match(css, /font-family:Georgia, 'Times New Roman', serif !important/);
  assert.match(css, /line-height:1\.8 !important/);
  assert.match(css, /html\{font-size:120% !important\}/);
  assert.match(css, /body\{max-width:28em !important/);
  assert.match(css, /html p,html li,html blockquote,html dd,html dt,html td\{text-align:justify !important\}/);
});

test("margins set the space at the left and right of the page, and leave top and bottom alone", () => {
  const css = appearanceCss(set({ margins: "large" }));
  assert.match(css, /body\{padding-left:3em !important;padding-right:3em !important\}/);
  assert.doesNotMatch(css, /padding-top|padding-bottom/);
  assert.equal(appearanceCss(set({ margins: "book" })), "");
  assert.match(appearanceCss(set({ margins: "small" }), ".sample"), /\.sample\{padding-left:0\.5em/);
});

test("the size is kept to the allowed range", () => {
  assert.match(appearanceCss(set({ textSize: 400 })), /font-size:250% !important/);
  assert.match(appearanceCss(set({ textSize: 10 })), /font-size:70% !important/);
});

test("a size of 100 leaves the book's own size alone", () => {
  assert.doesNotMatch(appearanceCss(set({ textSize: 100 })), /font-size/);
});

test("a scope targets a preview box instead of the page", () => {
  const css = appearanceCss(set({ theme: "sepia", width: "wide" }), ".sample");
  assert.match(css, /\.sample\{background-color:#f4ecd8 !important\}/);
  assert.match(css, /\.sample\{max-width:56em/);
  assert.doesNotMatch(css, /html/);
});

test("only fixed values reach the CSS: an unknown choice adds nothing", () => {
  const bad = { ...DEFAULT_READER, theme: "x; } body { display:none", font: "book" } as unknown as ReaderSettings;
  assert.equal(appearanceCss(bad), "");
});
