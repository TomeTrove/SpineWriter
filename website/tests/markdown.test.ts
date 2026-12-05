import { test } from "node:test";
import assert from "node:assert/strict";
import { calloutKind, renderMarkdown } from "../lib/markdown.ts";
import { parsePage } from "../lib/docs.ts";

test("a quote that starts with a callout tag names its kind and keeps the rest", () => {
  assert.deepEqual(calloutKind("[!NOTE] Save first."), { kind: "note", title: "Note", rest: "Save first." });
  assert.deepEqual(calloutKind("[!WARNING]\nCareful"), { kind: "warning", title: "Warning", rest: "Careful" });
  assert.equal(calloutKind("A normal quote"), null);
  assert.equal(calloutKind("[!UNKNOWN] nope"), null);
});

test("callouts become styled boxes with a title", async () => {
  const { html } = await renderMarkdown("> [!TIP]\n> Use Ctrl+S.\n");
  assert.match(html, /<aside class="callout callout-tip">/);
  assert.match(html, /<p class="callout-title">Tip<\/p>/);
  assert.match(html, /Use Ctrl\+S\./);
});

test("headings get ids and are listed for the contents, without the anchor symbol", async () => {
  const { headings } = await renderMarkdown("## Dry run\n\nText.\n\n### Logs\n\nMore.\n");
  assert.deepEqual(headings, [
    { id: "dry-run", text: "Dry run", level: 2 },
    { id: "logs", text: "Logs", level: 3 },
  ]);
});

test("images and links get the base path when the site has one", async () => {
  const { html } = await renderMarkdown("![Shot](/screenshots/find.png)\n\n[Guide](/docs/scripts/)\n\n[Out](https://example.com)\n", "/SpineWriter");
  assert.match(html, /src="\/SpineWriter\/screenshots\/find\.png"/);
  assert.match(html, /href="\/SpineWriter\/docs\/scripts\/"/);
  assert.match(html, /href="https:\/\/example\.com"/, "outside links are not changed");
});

test("without a base path nothing is changed", async () => {
  const { html } = await renderMarkdown("[Guide](/docs/scripts/)\n", "");
  assert.match(html, /href="\/docs\/scripts\/"/);
});

test("code is highlighted with both themes as CSS variables", async () => {
  const { html } = await renderMarkdown("```ts\nconst a = 1;\n```\n");
  assert.match(html, /--shiki-light:/);
  assert.match(html, /--shiki-dark:/);
});

test("a page's first heading is shown as its title, not repeated in the body", () => {
  const page = parsePage("x", "---\ntitle: \"X\"\nsection: User guide\norder: 3\n---\n\n# X\n\nBody text.\n");
  assert.equal(page.title, "X");
  assert.equal(page.section, "User guide");
  assert.equal(page.order, 3);
  assert.equal(page.body.trim(), "Body text.");
});
