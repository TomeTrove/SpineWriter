// Run with: node --test tests/settings-options.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { BISAC_DEFAULTS, DEFAULT_FORMAT, DEFAULTS, DEFAULT_ROLES, defaultSubjects, fromJson, toJson } from "../src/lib/format/options.ts";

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
  assert.deepEqual(fromJson({}).subjects, defaultSubjects());
  assert.deepEqual(fromJson({ subjects: "Poetry" }).subjects, defaultSubjects());
  // The BISAC categories are in the defaults, with their scheme and code.
  const fiction = defaultSubjects().filter((s) => s.label.toLowerCase() === "fiction");
  assert.deepEqual(fiction, [{ label: "Fiction", authority: "BISAC", term: "FIC000000" }], "one Fiction, the coded one");
  assert.equal(BISAC_DEFAULTS.length, 25);
  assert.deepEqual(
    defaultSubjects().find((s) => s.label === "Fantasy"),
    { label: "Fantasy", authority: "Thema", term: "FM" },
  );
  assert.equal(defaultSubjects().find((s) => s.label === "History")?.authority, "BISAC", "BISAC keeps the shared headings");
  // No heading appears twice, ignoring case.
  const labels = defaultSubjects().map((s) => s.label.toLowerCase());
  assert.equal(new Set(labels).size, labels.length);
});

test("a subjects list is trimmed, and blanks, non-text and repeats are dropped", () => {
  const s = fromJson({ subjects: [" Poetry ", "", 42, "poetry", "Cookery", null, "Cookery"] });
  assert.deepEqual(s.subjects, [{ label: "Poetry" }, { label: "Cookery" }]);
});

test("an empty subjects list turns the suggestions off", () => {
  assert.deepEqual(fromJson({ subjects: [] }).subjects, []);
});

test("a subject can name its scheme and code, and a term without a scheme is dropped", () => {
  const s = fromJson({
    subjects: [
      { label: "FICTION / Occult & Supernatural", authority: " BISAC ", term: "FIC024000" },
      { label: "Number Theory", term: "11" },
      { label: "Poetry", authority: "" },
    ],
  });
  assert.deepEqual(s.subjects, [
    { label: "FICTION / Occult & Supernatural", authority: "BISAC", term: "FIC024000" },
    { label: "Number Theory" },
    { label: "Poetry" },
  ]);
});

test("strings and objects can be mixed, and repeats are dropped by heading, scheme and code", () => {
  const s = fromJson({
    subjects: ["Poetry", { label: "Poetry", authority: "BISAC", term: "P1" }, { label: "Poetry", authority: "BISAC", term: "P1" }],
  });
  assert.deepEqual(s.subjects, [{ label: "Poetry" }, { label: "Poetry", authority: "BISAC", term: "P1" }]);
});

test("subjects are written as plain strings unless they carry a scheme", () => {
  const s = fromJson({ subjects: ["Poetry", { label: "Fiction", authority: "BISAC", term: "FIC" }] });
  assert.deepEqual(toJson(s).subjects, ["Poetry", { label: "Fiction", authority: "BISAC", term: "FIC" }]);
});

test("schemes are trimmed and de-duplicated, and fall back to the defaults when not a list", () => {
  assert.deepEqual(fromJson({ subjectSchemes: [" Thema ", "thema", "", "WGS"] }).subjectSchemes, ["Thema", "WGS"]);
  assert.deepEqual(fromJson({ subjectSchemes: "BISAC" }).subjectSchemes, ["BISAC", "Thema"]);
});

test("roles need a three-letter lowercase code and a label, and authors come first", () => {
  const s = fromJson({
    roles: [
      { code: "nrt", label: "Narrator" },
      { code: "NRT", label: "Shouty" },
      { code: "ab", label: "Too short" },
      { code: "edt", label: " " },
      { code: "edt", label: "Editor" },
      { code: "edt", label: "Editor again" },
      { code: "aut", label: "Writer" },
    ],
  });
  assert.deepEqual(s.roles, [
    { code: "aut", label: "Writer" },
    { code: "nrt", label: "Narrator" },
    { code: "edt", label: "Editor" },
  ]);
});

test("a role list without an author still offers one", () => {
  assert.equal(fromJson({ roles: [{ code: "nrt", label: "Narrator" }] }).roles[0].code, "aut");
});

test("a missing role list gives the default roles", () => {
  assert.deepEqual(fromJson({}).roles, DEFAULT_ROLES);
});

test("scripts may use Chrome only when the setting says so, and the path is trimmed", () => {
  assert.deepEqual(fromJson({}).scripts, { allowChrome: false, chromePath: "" });
  assert.deepEqual(fromJson({ scripts: { allowChrome: "yes", chromePath: "  C:\\Chrome\\chrome.exe " } }).scripts, {
    allowChrome: false,
    chromePath: "C:\\Chrome\\chrome.exe",
  });
  assert.equal(fromJson({ scripts: { allowChrome: true } }).scripts.allowChrome, true);
});

test("the new-book language must look like a language tag, and rights are trimmed", () => {
  assert.deepEqual(fromJson({ newBook: { language: "en-GB", rights: "  CC BY  " } }).newBook, {
    language: "en-GB",
    rights: "CC BY",
  });
  assert.deepEqual(fromJson({ newBook: { language: "not a language" } }).newBook, { language: "en", rights: "" });
});
