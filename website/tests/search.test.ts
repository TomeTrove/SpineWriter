import { test } from "node:test";
import assert from "node:assert/strict";
import { buildSearchIndex } from "../lib/search.ts";
import { plainText } from "../lib/markdown-text.ts";

test("the index has a page entry and an entry for each heading, with addresses to open", () => {
  const index = buildSearchIndex([
    {
      slug: "scripts",
      title: "Scripts",
      section: "User guide",
      text: "Write scripts.",
      headings: [{ id: "dry-run", text: "Dry run" }],
    },
  ]);
  assert.equal(index.length, 2);
  assert.deepEqual(index[0], {
    url: "/docs/scripts/",
    title: "Scripts",
    heading: "",
    section: "User guide",
    text: "Write scripts.",
  });
  assert.equal(index[1].url, "/docs/scripts/#dry-run");
  assert.equal(index[1].heading, "Dry run");
});

test("plain text keeps the words of a page and drops the markup", () => {
  const markdown = "## Find & Replace\n\nSee [the guide](/docs/x/) and ![shot](/s.png).\n\n```ts\nconst a = 1;\n```\n\n- **Regex** is `on`";
  const text = plainText(markdown);
  assert.match(text, /Find & Replace/);
  assert.match(text, /See the guide and/);
  assert.match(text, /const a = 1;/, "code words stay searchable");
  assert.doesNotMatch(text, /[*`#\[\]]/);
  assert.match(text, /Regex is on/);
});
