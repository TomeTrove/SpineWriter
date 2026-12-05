// Tide Table: five short poems in two parts. Reflowable verse, with the line breaks kept.
import { buildEpub, esc } from "./lib/epub.mjs";

const PARTS = [
  {
    title: "Part One: The Shore",
    poems: [
      { title: "Low Tide", lines: ["The sea goes out the way a guest does,", "slowly, with a look back at the door,", "and leaves on the sand its small gifts:", "a comb, a bottle, a shoe, a word."] },
      { title: "Shells", lines: ["Each shell is a room", "that someone once lived in,", "and then, quite kindly,", "left the lights on for the next."] },
    ],
  },
  {
    title: "Part Two: The Night Watch",
    poems: [
      { title: "Lamp", lines: ["I climbed the stairs with a match in my hand.", "The glass was cold. The brass was old.", "Somewhere below me a boat was lost,", "and somewhere above, the stars were not."] },
      { title: "Fog", lines: ["The fog arrived without a sound,", "took the harbour, took the bell,", "and left only the voice of the buoy", "calling, calling, to say it is still there."] },
      { title: "Morning", lines: ["The sun came back as if it had only stepped out.", "The keeper wrote a single line in the book:", "Lit. Clear. Everyone home.", "Then she slept until the gulls woke her."] },
    ],
  },
];

export function buildPoetry(cover) {
  const pages = [];
  const contents = [];
  for (const part of PARTS) {
    const children = [];
    for (const poem of part.poems) {
      const n = pages.length + 1;
      const href = `text/poem-${String(n).padStart(2, "0")}.xhtml`;
      pages.push({
        href,
        title: poem.title,
        body: `    <h1>${esc(poem.title)}</h1>\n    <p class="poem">${poem.lines.map((l) => esc(l)).join("<br/>\n")}</p>`,
      });
      children.push({ title: poem.title, href });
    }
    contents.push({ title: part.title, href: children[0].href, children });
  }
  return buildEpub({
    id: "urn:uuid:2f4a6c8e-1b3d-4f5a-9c7e-0a2b4d6f8a1c",
    cover: { href: "images/cover.png", data: cover },
    title: "Tide Table",
    creator: "Ada Example",
    language: "en",
    description: "Five short poems about the sea, the shore and a lamp kept lit at night.",
    modified: "2026-01-01T00:00:00Z",
    css: `body { font-family: Georgia, serif; line-height: 1.6; margin: 6%; }
h1 { text-align: center; font-size: 1.5em; margin: 2em 0 1em; }
.poem { margin: 0 0 1em; text-align: center; font-style: italic; }
`,
    pages: [
      { href: "cover.xhtml", title: "Cover", body: `    <div style="text-align:center"><img src="images/cover.png" alt="Tide Table, a grey sea under a pale sky" style="max-width:100%;max-height:100vh"/></div>` },
      ...pages,
    ],
    contents,
  });
}
