// Run with: node --test tests/links.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { isWebAddress } from "../src/lib/metadata/links.ts";

test("http and https addresses can be opened", () => {
  assert.equal(isWebAddress("https://example.com/book"), true);
  assert.equal(isWebAddress("  http://example.com  "), true);
});

test("other schemes, plain text and empty values cannot", () => {
  assert.equal(isWebAddress("javascript:alert(1)"), false);
  assert.equal(isWebAddress("file:///C:/secret.txt"), false);
  assert.equal(isWebAddress("mailto:someone@example.com"), false);
  assert.equal(isWebAddress("example.com"), false);
  assert.equal(isWebAddress("Print edition, 1998"), false);
  assert.equal(isWebAddress(""), false);
  assert.equal(isWebAddress("   "), false);
});
