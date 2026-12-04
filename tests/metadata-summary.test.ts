// Run with: node --test tests/metadata-summary.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { collectionLine, contributorGroups, seriesLine } from "../src/lib/metadata/summary.ts";

const ROLES = [
  { code: "nrt", label: "Narrator" },
  { code: "trl", label: "Translator" },
  { code: "edt", label: "Editor" },
];

test("authors come first, then each role in the settings' order", () => {
  const groups = contributorGroups(
    ["Ann Author"],
    [
      { name: "Eve Editor", role: "edt" },
      { name: "Nora Voice", role: "nrt" },
      { name: "Tom Words", role: "trl" },
    ],
    ROLES,
  );
  assert.deepEqual(groups, [
    { label: "Authors", names: ["Ann Author"] },
    { label: "Narrator", names: ["Nora Voice"] },
    { label: "Translator", names: ["Tom Words"] },
    { label: "Editor", names: ["Eve Editor"] },
  ]);
});

test("a role the settings do not list is shown by its code, after the listed roles", () => {
  const groups = contributorGroups(
    [],
    [
      { name: "Ida Ink", role: "ill" },
      { name: "Nora Voice", role: "nrt" },
    ],
    ROLES,
  );
  assert.deepEqual(groups, [
    { label: "Narrator", names: ["Nora Voice"] },
    { label: "ill", names: ["Ida Ink"] },
  ]);
});

test("several people in one role are listed together, in order", () => {
  const groups = contributorGroups(
    ["First", "Second"],
    [
      { name: "Eve A", role: "edt" },
      { name: "Eve B", role: "edt" },
    ],
    ROLES,
  );
  assert.deepEqual(groups[0].names, ["First", "Second"]);
  assert.deepEqual(groups[1], { label: "Editor", names: ["Eve A", "Eve B"] });
});

test("nothing gives no groups", () => {
  assert.deepEqual(contributorGroups([], [], ROLES), []);
});

test("series shows its number when it has one", () => {
  assert.equal(seriesLine("The Lantern Saga", "2"), "The Lantern Saga, no. 2");
  assert.equal(seriesLine("The Lantern Saga", "1.5"), "The Lantern Saga, no. 1.5");
  assert.equal(seriesLine("The Lantern Saga", ""), "The Lantern Saga");
  assert.equal(seriesLine("", "2"), "");
  assert.equal(seriesLine("   ", ""), "");
});

test("collections show their number and type", () => {
  assert.equal(collectionLine({ name: "Night Shelf", kind: "series", position: "1.5" }), "Night Shelf no. 1.5 (series)");
  assert.equal(collectionLine({ name: "Dark Set", kind: "set", position: "" }), "Dark Set (set)");
  assert.equal(collectionLine({ name: "Bare", kind: "", position: "" }), "Bare");
});
