// Generates the SpineWriter SVG masters from the black-and-white quill in source/quill-bw.svg,
// then rasterizes them into PNG and ICO outputs in assets/dist/.
//
// Usage (from the assets/ folder):
//   npm install --no-save @resvg/resvg-js
//   node build-assets.mjs
//   (optional) remove assets/node_modules afterwards; it is not needed to use the outputs.

import { Resvg } from "@resvg/resvg-js";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const dist = join(here, "dist");
mkdirSync(dist, { recursive: true });

// SpineWriter palette
const NAVY = "#14213D";
const IVORY = "#F4EBD9";
const GOLD = "#E9B44C";
const BLACK = "#000000";

// Segoe UI is used by the social cover text. Loaded explicitly so output does not depend on installed fonts.
const font = {
  loadSystemFonts: false,
  fontFiles: ["C:/Windows/Fonts/segoeui.ttf", "C:/Windows/Fonts/segoeuib.ttf"],
  defaultFontFamily: "Segoe UI",
};

// ---- Quill source -------------------------------------------------------
// The artwork's paths sit inside a group that maps a 2560-unit traced space into the 256-unit viewBox.
const src = readFileSync(join(here, "source", "quill-bw.svg"), "utf8");
const m = src.match(/<g transform="translate\(0\.000000,256\.000000\)[^>]*>([\s\S]*)<\/g>\s*<\/svg>/);
if (!m) throw new Error("Could not find the quill path group in source/quill-bw.svg");
const quillPaths = m[1];

// Measure the quill's real bounding box by rendering it once and scanning the alpha channel.
function measureQuill() {
  const probe = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="1024" height="1024">` +
    `<g transform="translate(0,256) scale(0.1,-0.1)" fill="#000" stroke="none">${quillPaths}</g></svg>`;
  const img = new Resvg(probe, { font }).render();
  const { width, height, pixels } = img;
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (pixels[(y * width + x) * 4 + 3] > 0) {
        if (x < x0) x0 = x;
        if (x > x1) x1 = x;
        if (y < y0) y0 = y;
        if (y > y1) y1 = y;
      }
    }
  }
  const k = 256 / width; // convert pixels back to viewBox units
  return { x0: x0 * k, y0: y0 * k, x1: (x1 + 1) * k, y1: (y1 + 1) * k };
}
const bb = measureQuill();
const bbW = bb.x1 - bb.x0;
const bbH = bb.y1 - bb.y0;

// Returns the quill, recoloured and centred in a 256-unit box, with its longest side set to `target` units.
// `boldUnits` > 0 adds a stroke of that many 256-box units in the same colour, which thickens the fine lines
// so the quill stays readable at small sizes.
function quill(fill, target, { cx = 128, cy = 128, boldUnits = 0 } = {}) {
  const s = target / Math.max(bbW, bbH);
  const tx = cx - s * (bb.x0 + bbW / 2);
  const ty = cy - s * (bb.y0 + bbH / 2);
  // Inside the inner group the coordinates are scaled by 0.1, then by s, so convert units to stroke-width.
  const stroke = boldUnits > 0
    ? ` stroke="${fill}" stroke-width="${((10 * boldUnits) / s).toFixed(3)}" stroke-linejoin="round"`
    : ` stroke="none"`;
  return (
    `<g transform="translate(${tx.toFixed(3)} ${ty.toFixed(3)}) scale(${s.toFixed(5)})">` +
    `<g transform="translate(0,256) scale(0.1,-0.1)" fill="${fill}"${stroke}>${quillPaths}</g></g>`
  );
}

const SQUARE = `xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256"`;

// ---- Master SVGs ----------------------------------------------------------
const masters = {
  // Full-colour app icon: navy rounded square, ivory quill
  "icon.svg": `<svg ${SQUARE}>
  <rect width="256" height="256" rx="50" fill="${NAVY}"/>
  ${quill(IVORY, 160)}
</svg>
`,
  // Small-size app icon (16-48 px): larger quill with heavier strokes so it still reads when tiny
  "icon-small.svg": `<svg ${SQUARE}>
  <rect width="256" height="256" rx="50" fill="${NAVY}"/>
  ${quill(IVORY, 214, { boldUnits: 4 })}
</svg>
`,
  // Mark only, transparent background, gold quill for use on light or dark pages
  "icon-mark.svg": `<svg ${SQUARE}>
  ${quill(GOLD, 220)}
</svg>
`,
  // Single-colour silhouette for monochrome use
  "icon-mono.svg": `<svg ${SQUARE}>
  ${quill(BLACK, 230)}
</svg>
`,
  // Single-colour version for tiny sizes (16-32 px), with heavier strokes
  "icon-mono-small.svg": `<svg ${SQUARE}>
  ${quill(BLACK, 240, { boldUnits: 4 })}
</svg>
`,
  // Android maskable: full-bleed background, art inside the central safe zone
  "icon-maskable.svg": `<svg ${SQUARE}>
  <rect width="256" height="256" fill="${NAVY}"/>
  ${quill(IVORY, 150)}
</svg>
`,
  // GitHub social preview, 1280x640. Key content stays within the central 1120x560 area.
  "social-cover.svg": `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1280 640" width="1280" height="640">
  <rect width="1280" height="640" fill="${NAVY}"/>
  <svg x="60" y="60" width="520" height="520" viewBox="0 0 256 256" overflow="visible">
    ${quill(IVORY, 205)}
  </svg>
  <text x="630" y="300" font-family="Segoe UI" font-weight="700" font-size="100" fill="${IVORY}">SpineWriter</text>
  <rect x="634" y="352" width="120" height="6" rx="3" fill="${GOLD}"/>
  <text x="630" y="412" font-family="Segoe UI" font-size="44" fill="${GOLD}">A quill-sharp EPUB editor</text>
  <text x="630" y="470" font-family="Segoe UI" font-size="30" fill="${IVORY}" opacity="0.7">Write, structure and export EPUB books</text>
</svg>
`,
};
for (const [name, body] of Object.entries(masters)) {
  writeFileSync(join(here, name), body);
  console.log("generated", name);
}

// ---- Rasterize --------------------------------------------------------------
function render(svgName, width) {
  const svg = readFileSync(join(here, svgName));
  const resvg = new Resvg(svg, { fitTo: { mode: "width", value: width }, font });
  return resvg.render().asPng();
}

function write(name, buf) {
  writeFileSync(join(dist, name), buf);
  console.log("wrote", name);
}

// Square app icons. Sizes up to 48 px use the heavier small-size master so the quill stays legible.
const smallMax = 48;
const sizes = [16, 32, 48, 64, 128, 256, 512, 1024];
const iconPngs = {};
for (const s of sizes) {
  iconPngs[s] = render(s <= smallMax ? "icon-small.svg" : "icon.svg", s);
  write(`icon-${s}.png`, iconPngs[s]);
}
write("apple-touch-icon-180.png", render("icon.svg", 180));

// Mono silhouette for tiny sizes
write("icon-mono-16.png", render("icon-mono-small.svg", 16));
write("icon-mono-32.png", render("icon-mono-small.svg", 32));

// Quill only, no background, for use on dark surfaces such as the menu bar
write("icon-mark-32.png", render("icon-mark.svg", 32));

// Android maskable (full-bleed, mark inside the safe zone)
write("icon-maskable-512.png", render("icon-maskable.svg", 512));

// GitHub social preview (1280x640)
write("social-cover.png", render("social-cover.svg", 1280));

// Windows ICO: PNG-compressed entries (valid since Windows Vista)
function packIco(entries) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0); // reserved
  header.writeUInt16LE(1, 2); // type: icon
  header.writeUInt16LE(entries.length, 4);
  const dir = Buffer.alloc(16 * entries.length);
  let offset = 6 + dir.length;
  entries.forEach(({ size, buf }, i) => {
    const o = 16 * i;
    dir[o] = size >= 256 ? 0 : size; // width (0 means 256)
    dir[o + 1] = size >= 256 ? 0 : size; // height
    dir[o + 2] = 0; // palette colours
    dir[o + 3] = 0; // reserved
    dir.writeUInt16LE(1, o + 4); // colour planes
    dir.writeUInt16LE(32, o + 6); // bits per pixel
    dir.writeUInt32LE(buf.length, o + 8);
    dir.writeUInt32LE(offset, o + 12);
    offset += buf.length;
  });
  return Buffer.concat([header, dir, ...entries.map((e) => e.buf)]);
}

const icoSizes = [16, 32, 48, 64, 128, 256];
write("icon.ico", packIco(icoSizes.map((size) => ({ size, buf: iconPngs[size] }))));

