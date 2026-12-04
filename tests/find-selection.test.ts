// Run with: node --test tests/find-selection.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { nextSelection, withFileMatches, type FileMatches } from "../src/lib/find/selection.ts";
import type { Match } from "../src/lib/find/search.ts";

/** A match at `from`, with only the fields selection.ts reads. */
const at = (from: number): Match => ({ from, to: from + 3 }) as Match;

const RESULTS: FileMatches[] = [
  { name: "OEBPS/a.xhtml", matches: [at(10), at(40)] },
  { name: "OEBPS/b.xhtml", matches: [at(5)] },
];

test("with no results there is no selection", () => {
  assert.equal(nextSelection([], null), null);
  assert.equal(nextSelection([], { name: "x", from: 1 }), null);
});

test("with no selection the first match of the first file is chosen", () => {
  assert.deepEqual(nextSelection(RESULTS, null), { name: "OEBPS/a.xhtml", from: 10 });
});

test("a selection that is still a match is kept", () => {
  assert.deepEqual(nextSelection(RESULTS, { name: "OEBPS/b.xhtml", from: 5 }), { name: "OEBPS/b.xhtml", from: 5 });
});

test("a selection that is gone moves to the next match in the same file", () => {
  const after = [{ name: "OEBPS/a.xhtml", matches: [at(10), at(52)] }, RESULTS[1]];
  assert.deepEqual(nextSelection(after, { name: "OEBPS/a.xhtml", from: 40 }), { name: "OEBPS/a.xhtml", from: 52 });
});

test("when a file has no later match, the first match of the first file is chosen", () => {
  const last = [{ name: "OEBPS/a.xhtml", matches: [at(10)] }, RESULTS[1]];
  assert.deepEqual(nextSelection(last, { name: "OEBPS/a.xhtml", from: 40 }), { name: "OEBPS/a.xhtml", from: 10 });
});

test("a selection in a file that has gone uses the first match of the first file", () => {
  assert.deepEqual(nextSelection([RESULTS[1]], { name: "OEBPS/a.xhtml", from: 40 }), { name: "OEBPS/b.xhtml", from: 5 });
});

test("withFileMatches replaces one file's matches", () => {
  const updated = withFileMatches(RESULTS, "OEBPS/a.xhtml", [at(7)], ["OEBPS/a.xhtml", "OEBPS/b.xhtml"]);
  assert.deepEqual(updated, [
    { name: "OEBPS/a.xhtml", matches: [at(7)] },
    { name: "OEBPS/b.xhtml", matches: [at(5)] },
  ]);
});

test("a file with no matches left is dropped", () => {
  const updated = withFileMatches(RESULTS, "OEBPS/b.xhtml", [], ["OEBPS/a.xhtml", "OEBPS/b.xhtml"]);
  assert.deepEqual(updated, [RESULTS[0]]);
});

test("a new file is placed in book order", () => {
  const order = ["OEBPS/a.xhtml", "OEBPS/c.xhtml", "OEBPS/b.xhtml"];
  const updated = withFileMatches([RESULTS[0], RESULTS[1]], "OEBPS/c.xhtml", [at(1)], order);
  assert.deepEqual(
    updated.map((f) => f.name),
    ["OEBPS/a.xhtml", "OEBPS/c.xhtml", "OEBPS/b.xhtml"],
  );
});
