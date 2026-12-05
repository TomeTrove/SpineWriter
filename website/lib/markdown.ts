// Markdown to HTML, at build time. Code is highlighted here (Shiki), so the browser gets finished HTML.
import { unified } from "unified";
import remarkParse from "remark-parse";
import remarkGfm from "remark-gfm";
import remarkRehype from "remark-rehype";
import rehypeSlug from "rehype-slug";
import rehypeAutolinkHeadings from "rehype-autolink-headings";
import rehypePrettyCode from "rehype-pretty-code";
import rehypeStringify from "rehype-stringify";
import { visit } from "unist-util-visit";
import type { Blockquote, Paragraph, Root as MdRoot } from "mdast";
import type { Element, Root as HastRoot } from "hast";
import { BASE_PATH, withBase } from "./paths.ts";

export interface Heading {
  id: string;
  text: string;
  level: 2 | 3;
}

export interface Rendered {
  html: string;
  headings: Heading[];
}

const CALLOUT_TITLES: Record<string, string> = {
  NOTE: "Note",
  TIP: "Tip",
  IMPORTANT: "Important",
  WARNING: "Warning",
  CAUTION: "Caution",
};

/**
 * The kind of a GitHub-style callout ("[!NOTE]" and friends) that a quote starts with, with the rest of
 * its first line. Null for an ordinary quote.
 */
export function calloutKind(firstLine: string): { kind: string; title: string; rest: string } | null {
  const match = /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]\s*/.exec(firstLine);
  if (!match) return null;
  const name = match[1];
  return { kind: name.toLowerCase(), title: CALLOUT_TITLES[name], rest: firstLine.slice(match[0].length) };
}

/** Turns a quote that starts with "[!NOTE]" (and the other kinds) into a styled box with a title. */
function remarkCallouts() {
  return (tree: MdRoot) => {
    visit(tree, "blockquote", (node: Blockquote) => {
      const first = node.children[0];
      if (!first || first.type !== "paragraph") return;
      const text = first.children[0];
      if (!text || text.type !== "text") return;
      const found = calloutKind(text.value);
      if (!found) return;
      text.value = found.rest;
      if (text.value === "") first.children.shift();
      const title: Paragraph = {
        type: "paragraph",
        children: [{ type: "text", value: found.title }],
        data: { hProperties: { className: ["callout-title"] } },
      };
      node.children.unshift(title);
      node.data = {
        ...(node.data ?? {}),
        hName: "aside",
        hProperties: { className: ["callout", `callout-${found.kind}`] },
      } as Blockquote["data"];
    });
  };
}

/** Adds the base path to the root-relative images and links, so the site works under /<repo>/. */
function rehypeBasePath(base: string) {
  return (tree: HastRoot) => {
    if (base === "") return;
    visit(tree, "element", (node: Element) => {
      const key = node.tagName === "img" ? "src" : node.tagName === "a" ? "href" : null;
      if (!key) return;
      const value = node.properties?.[key];
      if (typeof value === "string") node.properties[key] = withBase(value, base);
    });
  };
}

/** Puts each table in a box that scrolls sideways, so a wide table does not widen a phone's page. */
function rehypeTableWrap() {
  return (tree: HastRoot) => {
    visit(tree, "element", (node: Element, index, parent) => {
      if (node.tagName !== "table" || !parent || index === undefined) return;
      const wrapper: Element = { type: "element", tagName: "div", properties: { className: ["table-wrap"] }, children: [node] };
      parent.children[index] = wrapper;
    });
  };
}

/** The headings with their ids, for the "On this page" list. The anchor link's "#" is left out of the text. */
function rehypeHeadings(out: Heading[]) {
  return (tree: HastRoot) => {
    visit(tree, "element", (node: Element) => {
      if (!/^h[23]$/.test(node.tagName)) return;
      const id = node.properties?.id;
      if (typeof id !== "string") return;
      out.push({ id, text: textOf(node), level: Number(node.tagName[1]) as 2 | 3 });
    });
  };
}

function textOf(node: Element): string {
  const parts: string[] = [];
  const walk = (n: Element | HastRoot["children"][number]): void => {
    if (n.type === "text") parts.push(n.value);
    if (n.type === "element" && String(n.properties?.className ?? "").includes("heading-anchor")) return;
    if ("children" in n) for (const child of n.children) walk(child as Element);
  };
  walk(node);
  return parts.join("").trim();
}

/** Renders one Markdown document to HTML, with its headings. */
export async function renderMarkdown(source: string, base: string = BASE_PATH): Promise<Rendered> {
  const headings: Heading[] = [];
  const file = await unified()
    .use(remarkParse)
    .use(remarkGfm)
    .use(remarkCallouts)
    .use(remarkRehype)
    .use(rehypeSlug)
    .use(rehypeAutolinkHeadings, {
      behavior: "append",
      properties: { className: ["heading-anchor"], ariaLabel: "Link to this section" },
      content: { type: "text", value: "#" },
    })
    .use(rehypeHeadings, headings)
    .use(rehypePrettyCode, { theme: { light: "github-light", dark: "github-dark-dimmed" }, keepBackground: false })
    .use(rehypeBasePath, base)
    .use(rehypeTableWrap)
    .use(rehypeStringify)
    .process(source);
  return { html: String(file), headings };
}
