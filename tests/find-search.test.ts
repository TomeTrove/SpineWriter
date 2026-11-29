// Run with: node --test tests/find-search.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  buildPattern,
  expandReplacement,
  findMatches,
  replaceAll,
  replaceOne,
  type SearchOptions,
} from "../src/lib/find/search.ts";

const opts = (query: string, extra: Partial<SearchOptions> = {}): SearchOptions => ({
  query,
  regex: false,
  matchCase: false,
  wholeWord: false,
  ...extra,
});

function pattern(query: string, extra: Partial<SearchOptions> = {}): RegExp {
  const result = buildPattern(opts(query, extra));
  if (!result.ok) throw new Error(result.error);
  return result.pattern;
}

test("plain queries are escaped, not treated as regex", () => {
  const p = pattern("a.b (c)");
  assert.equal(findMatches("a.b (c) axb (c) a.b (c)", p).matches.length, 2);
  assert.equal(findMatches("axb", p).matches.length, 0);
});

test("case-insensitive by default, case-sensitive when asked", () => {
  assert.equal(findMatches("The the THE", pattern("the")).matches.length, 3);
  assert.equal(findMatches("The the THE", pattern("the", { matchCase: true })).matches.length, 1);
});

test("whole word does not match inside longer words, including Unicode letters", () => {
  const text = "cat concatenate cats café caf écat cat_ 3cat";
  const hits = findMatches(text, pattern("cat", { wholeWord: true })).matches.map((m) => m.hit);
  assert.deepEqual(hits, ["cat"]);
  assert.equal(findMatches("café", pattern("caf", { wholeWord: true })).matches.length, 0);
  assert.equal(findMatches("naïve word", pattern("naïve", { wholeWord: true })).matches.length, 1);
});

test("regex mode and $1 / $2 / $& replacement", () => {
  const p = pattern("(\\w+)@(\\w+)", { regex: true });
  const out = replaceAll("ann@home and bob@work", p, "$2 at $1", true);
  assert.equal(out.text, "home at ann and work at bob");
  assert.equal(out.count, 2);
  assert.equal(replaceAll("x", pattern("x", { regex: true }), "[$&]", true).text, "[x]");
  assert.equal(replaceAll("x", pattern("x", { regex: true }), "$$", true).text, "$");
});

test("plain mode takes the replacement literally", () => {
  const out = replaceAll("price", pattern("price"), "$1 $& $$", false);
  assert.equal(out.text, "$1 $& $$");
});

test("named groups and out-of-range group numbers", () => {
  const p = pattern("(?<first>\\w+) (?<second>\\w+)", { regex: true });
  assert.equal(replaceAll("hello world", p, "$<second> $<first>", true).text, "world hello");
  // Group 9 does not exist here, so "$9" stays as written.
  assert.equal(replaceAll("ab", pattern("(a)b", { regex: true }), "$9", true).text, "$9");
  // "$12" with one group means group 1 followed by "2".
  assert.equal(replaceAll("ab", pattern("(a)b", { regex: true }), "$12", true).text, "a2");
});

test("expandReplacement handles $` and $' around the match", () => {
  const text = "one two three";
  const m = text.match(/two/)!;
  assert.equal(expandReplacement(m, text, "[$`|$']", true), "[one | three]");
});

test("invalid regex is reported, not thrown", () => {
  const result = buildPattern(opts("(unclosed", { regex: true }));
  assert.equal(result.ok, false);
  const empty = buildPattern(opts(""));
  assert.equal(empty.ok, false);
});

test("zero-length matches are skipped so the search always moves forward", () => {
  const p = pattern("a*", { regex: true });
  assert.deepEqual(findMatches("bbb", p).matches, []);
  assert.equal(findMatches("aab", p).matches.length, 1);
  assert.equal(replaceAll("bbb", p, "x", true).count, 0);
});

test("matches report line numbers and same-line context only", () => {
  const text = "first line\nsecond target here\nthird target";
  const { matches } = findMatches(text, pattern("target"));
  assert.deepEqual(
    matches.map((m) => [m.line, m.before, m.hit, m.after]),
    [
      [2, "second ", "target", " here"],
      [3, "third ", "target", ""],
    ],
  );
});

test("long context is shortened with an ellipsis", () => {
  const filler = "x".repeat(100);
  const text = `${filler} HIT ${filler}`;
  const [m] = findMatches(text, pattern("HIT")).matches;
  assert.ok(m.before.startsWith("…"));
  assert.ok(m.after.endsWith("…"));
  assert.ok(m.before.length <= 41 + 1);
});

test("the limit caps results and reports truncation", () => {
  const text = "a a a a a";
  const result = findMatches(text, pattern("a"), 3);
  assert.equal(result.matches.length, 3);
  assert.equal(result.truncated, true);
  assert.equal(findMatches(text, pattern("a"), 5).truncated, false);
});

test("replaceOne changes only the match at the given offset", () => {
  const text = "cat dog cat";
  const p = pattern("cat");
  const second = findMatches(text, p).matches[1];
  const out = replaceOne(text, p, second.from, "bird", false);
  assert.equal(out.text, "cat dog bird");
  assert.equal(out.replaced, true);
  assert.equal(replaceOne(text, p, 999, "bird", false).replaced, false);
});

test("after a replaceOne, searching again gives correct offsets", () => {
  const text = "ab ab ab";
  const p = pattern("ab");
  const first = findMatches(text, p).matches[0];
  const changed = replaceOne(text, p, first.from, "xxxx", false).text;
  const next = findMatches(changed, p).matches.map((m) => m.from);
  assert.deepEqual(next, [5, 8]);
});

test("replaceAll with no matches returns the same text", () => {
  const out = replaceAll("hello", pattern("zzz"), "y", false);
  assert.deepEqual(out, { text: "hello", count: 0 });
});
