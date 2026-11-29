// Run with: node --test tests/chapter-headings.test.ts
// Loads the bundled example script with the sandbox's two imports replaced by stand-ins, so it
// can be run against small chapters here.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import * as cheerio from "cheerio";

const SOURCE = readFileSync(new URL("../src-tauri/scripts-seed/example-chapter-headings.ts", import.meta.url), "utf8");
/** Loads the script's default export with the imports replaced. */
function loadScript(): (epub: unknown, ctx: unknown) => Promise<void> {
  const js = stripTypeScriptTypes(SOURCE)
    .replace(/^import .*$/gm, "")
    .replace("export default defineScript(", "return (")
    .replace("export default", "return");
  const body = `const defineScript = (f) => f;\nconst cheerio = CHEERIO;\n${js}`;
  return new Function("CHEERIO", body)(cheerio) as (epub: unknown, ctx: unknown) => Promise<void>;
}

interface Run {
  logs: string[];
  output: Record<string, string>;
  dirty: Set<string>;
}

/** Runs the script over chapters given as name -> body XHTML. */
async function run(chapters: Record<string, string>, dryRun = false): Promise<Run> {
  const logs: string[] = [];
  const output: Record<string, string> = { ...chapters };
  const dirty = new Set<string>();
  const epub = {
    async forEachChapter(fn: (chapter: unknown, index: number) => Promise<void>) {
      let i = 0;
      for (const name of Object.keys(chapters)) {
        const chapter = {
          href: name,
          async html() {
            return output[name];
          },
          async dom() {
            dirty.add(name);
            const $ = cheerio.load(output[name], { xml: true });
            // Write back on the next call to read the result.
            const wrapped = $;
            (chapter as { _dom?: unknown })._dom = wrapped;
            return wrapped;
          },
        };
        await fn(chapter, i++);
        const dom = (chapter as { _dom?: ReturnType<typeof cheerio.load> })._dom;
        if (dom && dirty.has(name)) output[name] = dom.xml();
      }
    },
  };
  const ctx = { dryRun, log: (...args: unknown[]) => logs.push(args.join(" ")), progress() {} };
  await loadScript()(epub, ctx);
  return { logs, output, dirty };
}

const page = (body: string) =>
  `<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title></head><body>${body}<p>It was a dark and stormy night, and the rain fell in torrents.</p></body></html>`;

const headings = (xhtml: string) => {
  const $ = cheerio.load(xhtml, { xml: true });
  return $("body").children().slice(0, 2).toArray().map((el) => `${el.name}:${$(el).text()}`);
};

test("a chapter with a number and title in the wrong tags and order is standardised", async () => {
  const r = await run({ "a.xhtml": page(`<h2>Chapter 5</h2><h1>A Grand Adventure</h1>`) });
  assert.deepEqual(headings(r.output["a.xhtml"]), ["h1:Chapter 5", "h2:A Grand Adventure"]);
  assert.ok(!r.output["a.xhtml"].includes("<h2>Chapter 5"), "the old number heading is removed");
});

test("number and title in one heading are split", async () => {
  const r = await run({ "a.xhtml": page(`<h1>Chapter Five: A Grand Adventure</h1>`) });
  assert.deepEqual(headings(r.output["a.xhtml"]), ["h1:Chapter 5", "h2:A Grand Adventure"]);
});

test("a roman numeral in a paragraph and the title in a titled class are read", async () => {
  const r = await run({ "a.xhtml": page(`<p class="chapter">Chapter V</p><p class="title">A Grand Adventure</p>`) });
  assert.deepEqual(headings(r.output["a.xhtml"]), ["h1:Chapter 5", "h2:A Grand Adventure"]);
});

test("a bare number on its own line is the number", async () => {
  const r = await run({ "a.xhtml": page(`<div><span>5</span></div><h2>A Grand Adventure</h2>`) });
  assert.deepEqual(headings(r.output["a.xhtml"]), ["h1:Chapter 5", "h2:A Grand Adventure"]);
});

test("a chapter with no number is numbered in reading order", async () => {
  const r = await run({
    "one.xhtml": page(`<h1>The Start</h1>`),
    "two.xhtml": page(`<h1>The Middle</h1>`),
  });
  assert.deepEqual(headings(r.output["one.xhtml"]), ["h1:Chapter 1", "h2:The Start"]);
  assert.deepEqual(headings(r.output["two.xhtml"]), ["h1:Chapter 2", "h2:The Middle"]);
  assert.ok(r.logs.some((l) => l.includes("number from reading order")));
});

test("a chapter with a number but no title gets only the h1", async () => {
  const r = await run({ "a.xhtml": page(`<h1>Chapter 3</h1>`) });
  const $ = cheerio.load(r.output["a.xhtml"], { xml: true });
  assert.equal($("body > h1").text(), "Chapter 3");
  assert.equal($("body > h2").length, 0);
  assert.ok(r.logs.some((l) => l.includes("no title found")));
});

test("a chapter already in the standard form is not rewritten", async () => {
  const original = page(`<h1>Chapter 4</h1><h2>The Quiet Years</h2>`);
  const r = await run({ "a.xhtml": original });
  assert.equal(r.output["a.xhtml"], original);
  assert.equal(r.dirty.has("a.xhtml"), false, "the chapter is not marked for saving");
  assert.ok(r.logs.some((l) => l.includes("already standard")));
});

test("the cover and copyright pages are skipped", async () => {
  const cover = page(`<p><img src="cover.jpg"/></p>`);
  const copyright = page(`<h1>Copyright</h1><p>Published by someone.</p>`);
  const r = await run({ "cover.xhtml": cover, "copy.xhtml": copyright });
  assert.equal(r.output["cover.xhtml"], cover);
  assert.equal(r.output["copy.xhtml"], copyright);
  assert.equal(r.dirty.size, 0);
  assert.ok(r.logs.some((l) => l.includes("cover.xhtml: skipped")));
});

test("body text after the headings is kept as it was", async () => {
  const r = await run({ "a.xhtml": page(`<h1>Chapter 2</h1><h2>Two</h2>`) });
  assert.ok(r.output["a.xhtml"].includes("It was a dark and stormy night"));
});

test("a dry run changes nothing and logs what would happen", async () => {
  const original = page(`<h2>Chapter 9</h2><h1>Nine</h1>`);
  const r = await run({ "a.xhtml": original }, true);
  assert.equal(r.output["a.xhtml"], original);
  assert.equal(r.dirty.size, 0);
  assert.ok(r.logs.some((l) => l.includes("would become Chapter 9: Nine")));
});

test("titles with markup characters are escaped", async () => {
  const r = await run({ "a.xhtml": page(`<h1>Chapter 1</h1><h2>Tom &amp; Jerry</h2>`) });
  assert.ok(r.output["a.xhtml"].includes("<h2>Tom &amp; Jerry</h2>"));
});
