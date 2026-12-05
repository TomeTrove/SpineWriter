// Reads the documentation and download pages from content/ at build time.
import fs from "node:fs";
import path from "node:path";
import matter from "gray-matter";
import { renderMarkdown, type Heading } from "./markdown.ts";
import { plainText } from "./markdown-text.ts";
import type { NavPage } from "./nav.ts";

export interface Page extends NavPage {
  description: string;
  /** The Markdown source, without its front matter. */
  body: string;
}

export interface RenderedPage extends Page {
  html: string;
  headings: Heading[];
  text: string;
}

const CONTENT = path.join(process.cwd(), "content");

/** A page from its file's text: front matter for the title, description, section and order. */
export function parsePage(slug: string, raw: string): Page {
  const { data, content } = matter(raw);
  const title = typeof data.title === "string" ? data.title : slug;
  return {
    slug,
    title,
    description: typeof data.description === "string" ? data.description : "",
    section: typeof data.section === "string" ? data.section : "Other",
    order: typeof data.order === "number" ? data.order : 999,
    // The first heading is shown as the page title, so it is not repeated in the body.
    body: content.replace(/^\s*#\s+.*\n/, ""),
  };
}

function readPages(dir: string): Page[] {
  return fs
    .readdirSync(dir)
    .filter((file) => file.endsWith(".md"))
    .map((file) => parsePage(file.replace(/\.md$/, ""), fs.readFileSync(path.join(dir, file), "utf8")));
}

/** Every documentation page, in reading order. */
export function docPages(): Page[] {
  return readPages(path.join(CONTENT, "docs")).sort((a, b) => a.order - b.order);
}

/** A page of the download section (content/pages), by slug. */
export function standalonePage(slug: string): Page {
  const file = path.join(CONTENT, "pages", `${slug}.md`);
  return parsePage(slug, fs.readFileSync(file, "utf8"));
}

const cache = new Map<string, RenderedPage>();

/** A documentation page, rendered to HTML (cached for the build). */
export async function renderDocPage(slug: string): Promise<RenderedPage> {
  const cached = cache.get(slug);
  if (cached) return cached;
  const page = docPages().find((p) => p.slug === slug);
  if (!page) throw new Error(`No documentation page called ${slug}`);
  const { html, headings } = await renderMarkdown(page.body);
  const rendered: RenderedPage = { ...page, html, headings, text: plainText(page.body) };
  cache.set(slug, rendered);
  return rendered;
}
