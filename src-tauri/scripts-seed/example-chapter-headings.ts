import { defineScript } from "spinewriter";
import * as cheerio from "cheerio";

// Example: give every chapter the same opening headings:
//
//   <h1>Chapter 5</h1>
//   <h2>A Grand Adventure</h2>
//
// The number and title are read from the chapter's first short headings and text blocks,
// whatever their tags, order or wording. These all work:
//   <h2>Chapter 5</h2><h1>A Grand Adventure</h1>
//   <h1>Chapter Five: A Grand Adventure</h1>
//   <p class="chapter">Chapter V</p><p class="title">A Grand Adventure</p>
//
// A chapter with no number is numbered in reading order. A chapter with no title gets only the
// h1. Cover, contents and copyright pages are left alone. The headings they replace are removed.
//
// Run it with Dry run first: the log shows what each chapter would become. Changes become unsaved
// edits you can review and save. A chapter that already starts with the right headings is not
// touched.

const NUMBER_WORDS: Record<string, number> = {
  one: 1, two: 2, three: 3, four: 4, five: 5, six: 6, seven: 7, eight: 8, nine: 9, ten: 10,
  eleven: 11, twelve: 12, thirteen: 13, fourteen: 14, fifteen: 15, sixteen: 16, seventeen: 17,
  eighteen: 18, nineteen: 19, twenty: 20, thirty: 30, forty: 40, fifty: 50,
};
const ROMAN = /^(?=[ivxlcdm]+$)m{0,3}(cm|cd|d?c{0,3})(xc|xl|l?x{0,3})(ix|iv|v?i{0,3})$/i;
// "Chapter 5", "Chapter Five", "Chapter V", optionally followed by ":" or a dash.
const CHAPTER_LINE = /^(?:chapter|ch\.?)\s+([0-9]+|[a-z-]+)\b\s*(?:[:.\-–—|]\s*)?/i;
// Front and back matter, which is not numbered even when it has a heading.
const NOT_A_CHAPTER = /^(contents|table of contents|copyright|dedication|acknowledg|about the author|also by|cover|title page|index|notes|bibliography|glossary|epigraph|foreword|preface)\b/i;
const SKIP_TAGS = new Set(["script", "style", "img", "svg", "hr", "br"]);
const BLOCK = "p,div,h1,h2,h3,h4,h5,h6,section,header,footer,blockquote,ul,ol,li,table,figure,aside,nav";

type Candidate = { el: any; tag: string; cls: string; text: string };

interface Plan {
  number: number;
  numberFromOrder: boolean;
  title?: string;
  /** Elements that held the old number or title, to be removed. */
  remove: any[];
  alreadyStandard: boolean;
}

function romanToInt(text: string): number {
  const values: Record<string, number> = { i: 1, v: 5, x: 10, l: 50, c: 100, d: 500, m: 1000 };
  const digits = text.toLowerCase().split("").map((c) => values[c]);
  let total = 0;
  digits.forEach((value, i) => {
    total += value < (digits[i + 1] ?? 0) ? -value : value;
  });
  return total;
}

/** A chapter number from digits, a number word ("five", "twenty-one") or a roman numeral. */
function numberFrom(text: string): number | undefined {
  const t = text.trim().toLowerCase();
  if (/^\d+$/.test(t)) return Number(t);
  if (ROMAN.test(t)) return romanToInt(t);
  const parts = t.split("-");
  if (parts.every((p) => Object.hasOwn(NUMBER_WORDS, p))) {
    return parts.reduce((sum, p) => sum + NUMBER_WORDS[p], 0);
  }
  return undefined;
}

function clean(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

/** The text of a node, with line breaks read as spaces. */
function textOf(node: any): string {
  let out = "";
  for (const child of node.children ?? []) {
    if (child.type === "text") out += child.data;
    else if (child.type === "tag" && child.name === "br") out += " ";
    else if (child.type === "tag") out += textOf(child);
  }
  return out;
}

/** The short leaf blocks at the start of the chapter, in reading order. Stops at body text. */
function candidates($: any): Candidate[] {
  const out: Candidate[] = [];
  const picked = new Set<any>();
  for (const el of $("body").find("*").toArray()) {
    if (out.length >= 10) break;
    if (SKIP_TAGS.has(el.name)) continue;
    // Skip anything inside a block already taken, so "Chapter <em>5</em>" gives one candidate.
    let inside = false;
    for (let p = el.parent; p; p = p.parent) if (picked.has(p)) inside = true;
    if (inside) continue;
    if ($(el).find(BLOCK).length > 0) continue;
    const text = clean(textOf(el));
    if (!text) continue;
    if (text.length > 160) break;
    picked.add(el);
    out.push({ el, tag: el.name, cls: $(el).attr("class") ?? "", text });
  }
  return out;
}

/** Whether a short block could be a title: a heading, a titled class, or a short line without a full stop. */
function titleLike(c: Candidate): boolean {
  return /^h[1-6]$/.test(c.tag) || /title|heading/i.test(c.cls) || (c.text.length <= 60 && !/[.!?"”’]$/.test(c.text));
}

/** Works out the number and title of a chapter. Undefined when it is not a chapter (no heading, no number). */
function plan($: any, order: number): Plan | undefined {
  const cands = candidates($);
  let number: number | undefined;
  let numberAt = -1;
  let titleAt = -1;
  let title: string | undefined;

  // A line that starts with "Chapter 5".
  for (let i = 0; i < cands.length; i++) {
    const m = CHAPTER_LINE.exec(cands[i].text);
    const n = m ? numberFrom(m[1]) : undefined;
    if (m && n !== undefined) {
      number = n;
      numberAt = i;
      const rest = cands[i].text.slice(m[0].length).trim();
      if (rest) {
        title = rest;
        titleAt = i;
      }
      break;
    }
  }
  // A bare number on its own line, such as "5".
  if (number === undefined) {
    const bare = cands.findIndex((c) => /^\d+$/.test(c.text));
    if (bare >= 0) {
      number = Number(cands[bare].text);
      numberAt = bare;
    }
  }
  // The title on the line after the number.
  if (number !== undefined && title === undefined) {
    for (let j = numberAt + 1; j < cands.length; j++) {
      if (/^\d+$/.test(cands[j].text) || CHAPTER_LINE.test(cands[j].text)) continue;
      if (titleLike(cands[j])) {
        title = cands[j].text;
        titleAt = j;
      }
      break;
    }
  }
  // No number anywhere: the first heading is the title, and the chapter is numbered in order.
  const heading = cands.findIndex((c) => /^h[1-6]$/.test(c.tag));
  if (number === undefined) {
    if (heading < 0) return undefined;
    title = cands[heading].text;
    titleAt = heading;
  }
  if (title !== undefined && number === undefined && NOT_A_CHAPTER.test(title)) return undefined;

  const numberFromOrder = number === undefined;
  const finalNumber = number ?? order;
  const target = `Chapter ${finalNumber}`;
  const top = $("body").children().toArray() as any[];
  const first = top[0] && top[0].name === "h1" ? clean(textOf(top[0])) : "";
  const second = top[1] && top[1].name === "h2" ? clean(textOf(top[1])) : "";
  const alreadyStandard = first === target && (title ? second === title : second === "");

  const remove: any[] = [];
  if (numberAt >= 0) remove.push(cands[numberAt].el);
  if (titleAt >= 0 && titleAt !== numberAt) remove.push(cands[titleAt].el);
  return { number: finalNumber, numberFromOrder, title, remove, alreadyStandard };
}

/** Replaces the chapter's opening headings with the standard pair. */
function apply(found: Plan, $: any): void {
  for (const el of found.remove) $(el).remove();
  const escape = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const h1 = `<h1>Chapter ${found.number}</h1>`;
  const h2 = found.title ? `<h2>${escape(found.title)}</h2>` : "";
  $("body").prepend(h1 + h2);
}

export default defineScript(async (epub, ctx) => {
  let next = 1;
  let updated = 0;
  let skipped = 0;

  await epub.forEachChapter(async (chapter) => {
    // Plan on a copy first, so chapters that need no change are not marked for saving.
    const copy = cheerio.load(await chapter.html(), { xml: true });
    const found = plan(copy, next);
    if (!found) {
      skipped++;
      ctx.log(`${chapter.href}: skipped (no heading or chapter number)`);
      return;
    }
    const order = next;
    next = found.number + 1;
    const label = `Chapter ${found.number}${found.title ? `: ${found.title}` : " (no title found)"}`;
    const note = found.numberFromOrder ? " (number from reading order)" : "";

    if (found.alreadyStandard) {
      ctx.log(`${chapter.href}: already standard, ${label}`);
      return;
    }
    if (ctx.dryRun) {
      ctx.log(`${chapter.href}: would become ${label}${note}`);
      updated++;
      return;
    }
    const $ = await chapter.dom();
    const live = plan($, order);
    if (!live) return;
    apply(live, $);
    ctx.log(`${chapter.href}: ${label}${note}`);
    updated++;
  });

  ctx.log(`${updated} chapters ${ctx.dryRun ? "would be " : ""}updated, ${skipped} skipped`);
});
