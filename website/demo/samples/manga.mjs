// The Paper Boat: a black-and-white manga, ten pages, read right to left. Fixed layout: each page is an
// SVG image of 800 x 1200 that scales to fit the reader's window.
import { buildEpub, esc } from "./lib/epub.mjs";
import { svgDoc, rect, circle, poly, paperBoat, bubble, caption, screentone, speedLines, panelBorder, sea, cloud } from "./lib/art.mjs";

const W = 800;
const H = 1200;
const INK = "#111";

/** A panel: its frame, and the content drawn inside it (clipped to the frame). */
function panel(id, x, y, w, h, inner) {
  return `<clipPath id="${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath>
<g clip-path="url(#${id})"><rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#ffffff"/>${inner}</g>
${panelBorder(x, y, w, h, INK, 8)}`;
}

/** Shading: a screentone-filled area. */
const tone = (x, y, w, h) => rect(x, y, w, h, "url(#tone)");

const PAGES = [
  {
    alt: "Page one: a girl folds a sheet of paper in a small kitchen at dusk.",
    panels: [
      { x: 40, y: 40, w: 720, h: 360, inner: `${rect(0, 0, W, 360, "#f4f4f4")}${rect(560, 40, 120, 180, "#dcdcdc", 'stroke="#111" stroke-width="6"')}${poly([[300, 300], [520, 300], [420, 360]], "#999")}`, figure: "nao-folding" },
      { x: 40, y: 430, w: 340, h: 360, inner: `${tone(0, 0, 340, 360)}${speedLines(170, 180, 14, 120)}${paperBoat(170, 200, 0.8)}` },
      { x: 420, y: 430, w: 340, h: 360, inner: `${rect(0, 0, 340, 360, "#ffffff")}${caption(20, 20, "Nao folded her first boat in the last week of summer.", { chars: 22, size: 22 })}` },
      { x: 40, y: 830, w: 720, h: 330, inner: `${rect(0, 0, 720, 330, "#ffffff")}${bubble(260, 60, "Grandpa, it is finished!", { chars: 18, size: 30 })}` },
    ],
  },
  {
    alt: "Page two: the boat sails out of the kitchen sink and down the drain.",
    panels: [
      { x: 40, y: 40, w: 720, h: 500, inner: `${rect(0, 0, 720, 500, "#ffffff")}${paperBoat(360, 300, 1.1)}${bubble(40, 40, "Off you go, little sailor.", { chars: 16, size: 30 })}` },
      { x: 40, y: 570, w: 340, h: 280, inner: `${tone(0, 0, 340, 280)}${circle(170, 140, 90, "#ffffff")}` },
      { x: 420, y: 570, w: 340, h: 280, inner: `${rect(0, 0, 340, 280, "#ffffff")}${speedLines(170, 150, 20, 90)}` },
      { x: 40, y: 880, w: 720, h: 280, inner: `${rect(0, 0, 720, 280, "#ffffff")}${bubble(380, 40, "The boat slipped through the grate and vanished into the dark.", { chars: 24, size: 26 })}` },
    ],
  },
  {
    alt: "Page three: the drain tunnel opens onto a wide grey sea under a grey sky.",
    panels: [
      { x: 40, y: 40, w: 720, h: 480, inner: `${rect(0, 0, 720, 480, "#d9d9d9")}${sea(720, 480, 280, "#8c8c8c", "#b5b5b5")}${cloud(160, 120, 1.3, "#ffffff")}${paperBoat(360, 250, 0.9)}` },
      { x: 40, y: 550, w: 720, h: 320, inner: `${rect(0, 0, 720, 320, "#ffffff")}${bubble(120, 40, "Wait for me!", { chars: 14, size: 30 })}` },
      { x: 40, y: 900, w: 340, h: 260, inner: `${tone(0, 0, 340, 260)}` },
      { x: 420, y: 900, w: 340, h: 260, inner: `${rect(0, 0, 340, 260, "#ffffff")}${caption(20, 30, "Nao climbed out of the sink and ran.", { chars: 20, size: 24 })}` },
    ],
  },
  {
    alt: "Page four: Nao runs through the streets of the seaside town.",
    panels: [
      { x: 40, y: 40, w: 720, h: 300, inner: `${rect(0, 0, 720, 300, "#ffffff")}${rect(0, 240, 720, 60, "#999")}${rect(120, 60, 120, 180, "#cccccc", 'stroke="#111" stroke-width="5"')}${rect(420, 60, 120, 180, "#cccccc", 'stroke="#111" stroke-width="5"')}` },
      { x: 40, y: 360, w: 340, h: 380, inner: `${tone(0, 0, 340, 380)}${speedLines(170, 190, 18, 140)}` },
      { x: 420, y: 360, w: 340, h: 380, inner: `${rect(0, 0, 340, 380, "#ffffff")}${bubble(40, 140, "Slow down, Nao!", { chars: 14, size: 28 })}` },
      { x: 40, y: 760, w: 720, h: 400, inner: `${rect(0, 0, 720, 400, "#ffffff")}${caption(40, 40, "Grandpa was already on the harbour wall, watching the water.", { chars: 30, size: 24 })}` },
    ],
  },
  {
    alt: "Page five: the old man on the harbour wall holds out his hand.",
    panels: [
      { x: 40, y: 40, w: 720, h: 520, inner: `${rect(0, 0, 720, 520, "#ffffff")}${sea(720, 520, 300, "#9e9e9e", "#c8c8c8")}${circle(540, 110, 70, "#f2f2f2", 'stroke="#111" stroke-width="5"')}` },
      { x: 40, y: 590, w: 340, h: 300, inner: `${tone(0, 0, 340, 300)}${paperBoat(170, 180, 0.6)}` },
      { x: 420, y: 590, w: 340, h: 300, inner: `${rect(0, 0, 340, 300, "#ffffff")}${bubble(30, 60, "It sailed all the way to the harbour, you know.", { chars: 18, size: 24 })}` },
      { x: 40, y: 920, w: 720, h: 240, inner: `${rect(0, 0, 720, 240, "#ffffff")}${bubble(380, 40, "Then we must find it.", { chars: 16, size: 30 })}` },
    ],
  },
  {
    alt: "Page six: the two of them walk along the breakwater at low tide.",
    panels: [
      { x: 40, y: 40, w: 720, h: 360, inner: `${rect(0, 0, 720, 360, "#ffffff")}${sea(720, 360, 220, "#8a8a8a", "#b0b0b0")}${rect(0, 190, 720, 30, "#555")}` },
      { x: 40, y: 430, w: 340, h: 360, inner: `${tone(0, 0, 340, 360)}` },
      { x: 420, y: 430, w: 340, h: 360, inner: `${rect(0, 0, 340, 360, "#ffffff")}${speedLines(170, 180, 10, 80)}${caption(20, 280, "Low tide.", { chars: 12, size: 26 })}` },
      { x: 40, y: 820, w: 720, h: 340, inner: `${rect(0, 0, 720, 340, "#ffffff")}${bubble(360, 60, "Maybe it is still out there, waiting for us.", { chars: 20, size: 26 })}` },
    ],
  },
  {
    alt: "Page seven: the boat is caught in a rock pool, its sail bright in the sun.",
    panels: [
      { x: 40, y: 40, w: 720, h: 560, inner: `${rect(0, 0, 720, 560, "#ffffff")}${circle(360, 420, 200, "#e8e8e8", 'stroke="#111" stroke-width="4"')}${paperBoat(360, 360, 1)}` },
      { x: 40, y: 630, w: 340, h: 260, inner: `${tone(0, 0, 340, 260)}${speedLines(170, 130, 16, 90)}` },
      { x: 420, y: 630, w: 340, h: 260, inner: `${rect(0, 0, 340, 260, "#ffffff")}${bubble(30, 60, "There!", { chars: 8, size: 36 })}` },
      { x: 40, y: 920, w: 720, h: 240, inner: `${rect(0, 0, 720, 240, "#ffffff")}${caption(40, 40, "Nao reached into the cold water and lifted it out.", { chars: 32, size: 24 })}` },
    ],
  },
  {
    alt: "Page eight: Nao holds the wet boat up to her grandfather. He is smiling.",
    panels: [
      { x: 40, y: 40, w: 720, h: 540, inner: `${rect(0, 0, 720, 540, "#ffffff")}${paperBoat(360, 330, 1.3)}${circle(620, 430, 48, "#e8e8e8", 'stroke="#111" stroke-width="4"')}` },
      { x: 40, y: 610, w: 340, h: 300, inner: `${rect(0, 0, 340, 300, "#ffffff")}${bubble(30, 60, "It is a bit soggy.", { chars: 14, size: 28 })}` },
      { x: 420, y: 610, w: 340, h: 300, inner: `${tone(0, 0, 340, 300)}${speedLines(170, 150, 12, 80)}` },
      { x: 40, y: 930, w: 720, h: 230, inner: `${rect(0, 0, 720, 230, "#ffffff")}${bubble(380, 40, "Then it is a brave boat.", { chars: 16, size: 28 })}` },
    ],
  },
  {
    alt: "Page nine: that night Nao folds a second boat, and then a third.",
    panels: [
      { x: 40, y: 40, w: 720, h: 380, inner: `${rect(0, 0, 720, 380, "#ffffff")}${paperBoat(200, 240, 0.7)}${paperBoat(540, 220, 0.6)}` },
      { x: 40, y: 450, w: 720, h: 380, inner: `${tone(0, 0, 720, 380)}${circle(360, 190, 120, "#ffffff")}` },
      { x: 40, y: 860, w: 340, h: 300, inner: `${rect(0, 0, 340, 300, "#ffffff")}${caption(20, 40, "One for the sea. One for the harbour. One for Grandpa.", { chars: 18, size: 22 })}` },
      { x: 420, y: 860, w: 340, h: 300, inner: `${rect(0, 0, 340, 300, "#ffffff")}${bubble(30, 120, "Three boats, three journeys.", { chars: 18, size: 24 })}` },
    ],
  },
  {
    alt: "Page ten: the three boats sail together across the bay toward the lighthouse.",
    panels: [
      { x: 40, y: 40, w: 720, h: 900, inner: `${rect(0, 0, 720, 900, "#ffffff")}${sea(720, 900, 480, "#7a7a7a", "#a8a8a8")}${paperBoat(220, 360, 0.7)}${paperBoat(440, 300, 0.6)}${paperBoat(580, 420, 0.5)}${poly([[600, 60], [640, 60], [720, 440], [520, 440]], "#e6e6e6", 'opacity="0.6"')}` },
      { x: 40, y: 960, w: 720, h: 200, inner: `${rect(0, 0, 720, 200, "#ffffff")}${caption(40, 40, "The End", { chars: 10, size: 48 })}` },
    ],
  },
];

/** The SVG of one page. The figure name is not drawn; it exists for the reader of this source. */
function pageSvg(page, index) {
  const defs = screentone("tone", 10, "#222");
  const body = page.panels.map((p, i) => panel(`pg${index}-p${i}`, p.x, p.y, p.w, p.h, p.inner)).join("\n");
  return svgDoc(W, H, `<defs>${defs}</defs>${rect(0, 0, W, H, "#ffffff")}\n${body}`, page.alt);
}

export function buildManga(cover) {
  const assets = [];
  const pages = PAGES.map((page, i) => {
    const n = String(i + 1).padStart(2, "0");
    const href = `images/page-${n}.svg`;
    assets.push({ href, data: pageSvg(page, i + 1) });
    return {
      href: `text/page-${n}.xhtml`,
      title: `Page ${i + 1}`,
      viewport: `width=${W}, height=${H}`,
      body: `    <div style="text-align:center"><img src="../${href}" alt="${esc(page.alt)}" style="max-width:100%;max-height:100vh"/></div>`,
    };
  });
  return buildEpub({
    id: "urn:uuid:5b7d9e1f-2a4c-4e6b-8d0f-3a5c7e9b1d2f",
    title: "The Paper Boat",
    creator: "Ada Example",
    language: "en",
    description: "A girl folds a paper boat, and it sails away down the drain to the sea.",
    direction: "rtl",
    fixed: true,
    modified: "2026-01-01T00:00:00Z",
    cover: { href: "images/cover.png", data: cover },
    assets,
    pages: [
      { href: "cover.xhtml", title: "Cover", viewport: `width=${W}, height=${H}`, body: `    <div style="text-align:center"><img src="images/cover.png" alt="The Paper Boat, a manga cover with a paper boat" style="max-width:100%;max-height:100vh"/></div>` },
      ...pages,
    ],
    contents: pages.map((p) => ({ title: p.title, href: p.href })),
  });
}
