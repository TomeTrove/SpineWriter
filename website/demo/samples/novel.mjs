// Builds The Lantern Keeper (ten chapters) as an EPUB.
import { buildEpub, esc } from "./lib/epub.mjs";
import { NOVEL_CHAPTERS } from "./content-novel.mjs";

export function buildNovel(cover) {
  const chapters = NOVEL_CHAPTERS.map((c, i) => ({
    href: `text/ch${String(i + 1).padStart(2, "0")}.xhtml`,
    title: c.title,
    body: [
      `    <h1>${esc(c.title)}</h1>`,
      ...c.paragraphs.map((p) => `    <p>${esc(p)}</p>`),
      c.link ? `    <p>The letter that came in the spring is in the next chapter, <a href="${esc(c.link.href)}">${esc(c.link.text)}</a>.</p>` : "",
    ]
      .filter(Boolean)
      .join("\n"),
  }));
  return buildEpub({
    id: "urn:uuid:3c9e4f1a-7b2d-4e8a-9f60-2d5c8b1e7a40",
    title: "The Lantern Keeper",
    creator: "Ada Example",
    language: "en",
    description: "A keeper climbs the old lighthouse on a foggy night to guide the boats home.",
    modified: "2026-01-01T00:00:00Z",
    css: `body { font-family: Georgia, serif; line-height: 1.55; margin: 5%; }
h1 { text-align: center; margin: 2em 0 1em; font-size: 1.6em; }
p { text-indent: 1.2em; margin: 0 0 0.6em; }
`,
    cover: { href: "images/cover.png", data: cover },
    pages: [
      { href: "cover.xhtml", title: "Cover", body: `    <div style="text-align:center"><img src="images/cover.png" alt="The Lantern Keeper, a lighthouse on a dark sea" style="max-width:100%;max-height:100vh"/></div>` },
      ...chapters,
    ],
    contents: chapters.map((c) => ({ title: c.title, href: c.href })),
  });
}
