import { test } from "node:test";
import assert from "node:assert/strict";
import { neighbours, sectionsOf, type NavPage } from "../lib/nav.ts";

const PAGES: NavPage[] = [
  { slug: "scripts", title: "Scripts", section: "User guide", order: 6 },
  { slug: "getting-started", title: "Getting started", section: "User guide", order: 1 },
  { slug: "download", title: "Download", section: "Get it", order: 1 },
  { slug: "reader", title: "Reader", section: "User guide", order: 2 },
];

test("pages are grouped by section, in the order sections first appear, and by order within each", () => {
  const sections = sectionsOf(PAGES);
  assert.deepEqual(
    sections.map((s) => s.section),
    ["User guide", "Get it"],
  );
  assert.deepEqual(
    sections[0].pages.map((p) => p.slug),
    ["getting-started", "reader", "scripts"],
  );
});

test("previous and next follow the reading order across sections", () => {
  const reader = neighbours(PAGES, "reader");
  assert.equal(reader.prev?.slug, "getting-started");
  assert.equal(reader.next?.slug, "scripts");
  const scripts = neighbours(PAGES, "scripts");
  assert.equal(scripts.next?.slug, "download", "the next page can be in the next section");
  assert.equal(neighbours(PAGES, "getting-started").prev, null, "no previous page at the start");
  assert.equal(neighbours(PAGES, "download").next, null, "no next page at the end");
  assert.deepEqual(neighbours(PAGES, "missing"), { prev: null, next: null });
});
