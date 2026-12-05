// Pip and the Moon: a picture book, eight pages. Fixed layout: each page is a 800 x 1200 illustration with
// one line of text laid over it.
import { buildEpub, esc } from "./lib/epub.mjs";
import { svgDoc, sky, moon, stars, cat, rect, poly, circle, ground } from "./lib/art.mjs";

const W = 800;
const H = 1200;

const PAGES = [
  { text: "Pip lived in a small house at the top of a hill.", art: () => `${sky(W, H, "#2f2a7a", "#ff9ecb", "a1")}${stars([[120, 160, 6], [660, 220, 5], [560, 520, 4]])}${rect(260, 740, 280, 260, "#4d4a7e")}${poly([[230, 740], [400, 620], [570, 740]], "#3a3766")}${rect(340, 820, 60, 90, "#ffd36b")}${ground(W, H, 1000, "#6b5a9e")}` },
  { text: "Every night, Pip looked out of the window.", art: () => `${sky(W, H, "#2f2a7a", "#ff9ecb", "a2")}${stars([[120, 160, 6], [660, 220, 5]])}${rect(230, 300, 340, 380, "#4d4a7e", 'rx="10"')}${rect(300, 360, 110, 120, "#ffd36b")}${cat(470, 760, 1.5, "#ffb36b")}` },
  { text: "One night, the moon was round and very close.", art: () => `${sky(W, H, "#2f2a7a", "#ff9ecb", "a3")}${moon(400, 460, 220)}${stars([[120, 160, 6], [660, 220, 5], [140, 900, 4]])}${ground(W, H, 1000, "#6b5a9e")}` },
  { text: "“Hello, moon,” said Pip.", art: () => `${sky(W, H, "#2f2a7a", "#ff9ecb", "a4")}${moon(400, 440, 200)}${cat(400, 1020, 2, "#ffb36b")}${ground(W, H, 1080, "#6b5a9e")}` },
  { text: "The moon did not answer, but it smiled.", art: () => `${sky(W, H, "#2f2a7a", "#ff9ecb", "a5")}${moon(400, 440, 200)}${circle(340, 420, 14, "#7a6a2a")}${circle(460, 420, 14, "#7a6a2a")}${cat(400, 1020, 2, "#ffb36b")}${ground(W, H, 1080, "#6b5a9e")}` },
  { text: "Pip wanted to climb up and say hello properly.", art: () => `${sky(W, H, "#2f2a7a", "#ff9ecb", "a6")}${moon(400, 300, 160)}${cat(400, 1000, 1.8, "#ffb36b")}${stars([[120, 200, 5], [660, 300, 4]])}${ground(W, H, 1080, "#6b5a9e")}` },
  { text: "So Pip made a ladder of stars.", art: () => `${sky(W, H, "#2f2a7a", "#ff9ecb", "a7")}${moon(400, 280, 150)}${stars([[200, 520, 7], [300, 640, 7], [400, 760, 7], [500, 880, 7], [600, 1000, 7]])}${cat(600, 1100, 1.2, "#ffb36b")}` },
  { text: "And that is how Pip and the moon became friends.", art: () => `${sky(W, H, "#2f2a7a", "#ff9ecb", "a8")}${moon(400, 420, 200)}${cat(400, 980, 2, "#ffb36b")}${stars([[120, 160, 6], [660, 220, 5], [200, 900, 4], [640, 760, 4]])}${ground(W, H, 1080, "#6b5a9e")}` },
];

export function buildPictureBook(cover) {
  const assets = [];
  const pages = PAGES.map((page, i) => {
    const n = String(i + 1).padStart(2, "0");
    const href = `images/page-${n}.svg`;
    assets.push({ href, data: svgDoc(W, H, page.art(), page.text) });
    return {
      href: `text/page-${n}.xhtml`,
      title: `Page ${i + 1}`,
      viewport: `width=${W}, height=${H}`,
      body: `    <div class="page"><img src="../${href}" alt="${esc(page.text)}" class="art"/><p class="line">${esc(page.text)}</p></div>`,
    };
  });
  return buildEpub({
    id: "urn:uuid:9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b",
    title: "Pip and the Moon",
    creator: "Ada Example",
    language: "en",
    description: "A small cat makes friends with the moon.",
    fixed: true,
    modified: "2026-01-01T00:00:00Z",
    css: `body { margin: 0; }
.page { position: relative; width: ${W}px; height: ${H}px; overflow: hidden; }
.art { position: absolute; left: 0; top: 0; width: ${W}px; height: ${H}px; }
.line { position: absolute; left: 60px; right: 60px; bottom: 70px; margin: 0; padding: 22px 26px; background: rgba(255,255,255,0.92); border-radius: 22px; font-family: Georgia, serif; font-size: 40px; line-height: 1.3; text-align: center; color: #2f2a4a; }
`,
    cover: { href: "images/cover.png", data: cover },
    assets,
    pages: [
      { href: "cover.xhtml", title: "Cover", viewport: `width=${W}, height=${H}`, body: `    <div style="text-align:center"><img src="images/cover.png" alt="Pip and the Moon, a cat looking up at a big moon" style="max-width:100%;max-height:100vh"/></div>` },
      ...pages,
    ],
    contents: pages.map((p) => ({ title: p.title, href: p.href })),
  });
}
