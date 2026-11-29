// Table of contents of a book: the EPUB 3 nav document, or the EPUB 2 NCX file. Used by the
// reader's Contents list and by the scripts' `epub.toc()`.
import * as cheerio from "cheerio/slim";
import type { CheerioAPI } from "cheerio/slim";
import { dirOf, resolveHref } from "../files/paths.ts";
import { tocSource } from "../files/opf.ts";

export interface TocEntry {
  title: string;
  /** The href as written in the file, fragment included. */
  href: string;
  /** Archive path of the document, fragment removed. */
  path: string;
  children: TocEntry[];
}

/** Parses an EPUB 3 nav document. Uses the `toc` nav, or the first nav when none is marked. */
export function parseNavDocument(xhtml: string, navPath: string): TocEntry[] {
  const $ = cheerio.load(xhtml, { xml: true });
  const navs = $("nav").toArray();
  const toc = navs.find((el) => $(el).attr("epub:type") === "toc") ?? navs[0];
  if (!toc) return [];

  const readList = (ol: ReturnType<CheerioAPI>): TocEntry[] =>
    ol
      .children("li")
      .toArray()
      .map((li) => {
        const $li = $(li);
        const label = $li.children("a, span").first();
        const href = label.attr("href") ?? "";
        return {
          title: cleanTitle(label.text()),
          href,
          path: href ? resolveHref(dirOf(navPath), href) : "",
          children: readList($li.children("ol").first()),
        };
      });

  return readList($(toc).children("ol").first());
}

/** Parses an EPUB 2 NCX file. */
export function parseNcx(xml: string, ncxPath: string): TocEntry[] {
  const $ = cheerio.load(xml, { xml: true });

  const readPoints = (parent: ReturnType<CheerioAPI>): TocEntry[] =>
    parent
      .children("navPoint")
      .toArray()
      .map((point) => {
        const $point = $(point);
        const href = $point.children("content").first().attr("src") ?? "";
        return {
          title: cleanTitle($point.children("navLabel").first().text()),
          href,
          path: href ? resolveHref(dirOf(ncxPath), href) : "",
          children: readPoints($point),
        };
      });

  return readPoints($("navMap").first());
}

export function cleanTitle(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

/**
 * The book's contents. Returns an empty list when the book has no nav or NCX, or when that file
 * cannot be read or parsed; it never throws.
 */
export async function readToc(
  opf: string,
  opfPath: string,
  readText: (path: string) => Promise<string>,
): Promise<TocEntry[]> {
  const source = tocSource(opf, opfPath);
  if (!source) return [];
  try {
    const text = await readText(source.path);
    return source.kind === "nav" ? parseNavDocument(text, source.path) : parseNcx(text, source.path);
  } catch {
    return [];
  }
}
