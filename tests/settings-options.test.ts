// Run with: node --test tests/settings-options.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_FORMAT, DEFAULTS, DEFAULT_SUBJECTS, fromJson } from "../src/lib/format/options.ts";

test("an empty file gives the defaults", () => {
  assert.deepEqual(fromJson({}), DEFAULTS);
});

test("valid values are kept and invalid ones fall back to their defaults", () => {
  const s = fromJson({
    format: { printWidth: 80, useTabs: "yes", endOfLine: "crlf", tabWidth: -4, proseWrap: "always" },
  });
  assert.equal(s.format.printWidth, 80);
  assert.equal(s.format.endOfLine, "crlf");
  assert.equal(s.format.proseWrap, "always");
  assert.equal(s.format.useTabs, DEFAULT_FORMAT.useTabs, "a string is not a boolean");
  assert.equal(s.format.tabWidth, DEFAULT_FORMAT.tabWidth, "a negative width is refused");
});

test("per-language overrides keep only the options that are valid", () => {
  const s = fromJson({
    format: { overrides: { css: { singleQuote: true, printWidth: "wide" }, cobol: { printWidth: 1 } } },
  });
  assert.deepEqual(s.overrides, { css: { singleQuote: true } });
});

test("a language with no valid override gets no entry", () => {
  const s = fromJson({ format: { overrides: { json: { printWidth: "x" } } } });
  assert.deepEqual(s.overrides, {});
});

test("overrides can also sit at the top level", () => {
  const s = fromJson({ overrides: { markdown: { proseWrap: "never" } } });
  assert.deepEqual(s.overrides, { markdown: { proseWrap: "never" } });
});

test("without a subjects list the built-in suggestions are used", () => {
  assert.deepEqual(fromJson({}).subjects, DEFAULT_SUBJECTS);
  assert.deepEqual(fromJson({ subjects: "Poetry" }).subjects, DEFAULT_SUBJECTS);
});

test("a subjects list is trimmed, and blanks, non-text and repeats are dropped", () => {
  const s = fromJson({ subjects: [" Poetry ", "", 42, "poetry", "Cookery", null, "Cookery"] });
  assert.deepEqual(s.subjects, ["Poetry", "Cookery"]);
});

test("an empty subjects list turns the suggestions off", () => {
  assert.deepEqual(fromJson({ subjects: [] }).subjects, []);
});
