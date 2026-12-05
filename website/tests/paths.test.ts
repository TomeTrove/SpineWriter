// Run with: node --test tests/*.test.ts  (from the website folder)
import { test } from "node:test";
import assert from "node:assert/strict";
import { normalizeBase, withBase } from "../lib/paths.ts";

test("the base path is normalised: empty for a root site, one leading slash otherwise", () => {
  assert.equal(normalizeBase(""), "");
  assert.equal(normalizeBase("/"), "");
  assert.equal(normalizeBase("SpineWriter/"), "/SpineWriter");
  assert.equal(normalizeBase(" /SpineWriter "), "/SpineWriter");
});

test("root-relative addresses get the base path, once", () => {
  assert.equal(withBase("/docs/scripts/", "/SpineWriter"), "/SpineWriter/docs/scripts/");
  assert.equal(withBase("/SpineWriter/docs/scripts/", "/SpineWriter"), "/SpineWriter/docs/scripts/");
  assert.equal(withBase("/SpineWriter", "/SpineWriter"), "/SpineWriter");
});

test("other addresses are left alone", () => {
  assert.equal(withBase("https://github.com/x", "/SpineWriter"), "https://github.com/x");
  assert.equal(withBase("#section", "/SpineWriter"), "#section");
  assert.equal(withBase("//cdn.example/x.png", "/SpineWriter"), "//cdn.example/x.png");
  assert.equal(withBase("/docs/x/", ""), "/docs/x/", "a root site is unchanged");
});
