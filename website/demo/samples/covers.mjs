// Draws the cover of each sample as an SVG, then rasterises it to PNG with the Chrome installed on this
// machine (headless). Output: build/covers/<name>.png (1200x1800). Run with: node covers.mjs
import { writeFileSync, existsSync, mkdirSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { join, dirname } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { svgDoc, sky, moon, stars, lighthouse, sea, cat, paperBoat, lantern, cloud, rect, circle, poly } from "./lib/art.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, "build", "covers");
const CHROME = "C:/Program Files/Google/Chrome/Application/chrome.exe";
const W = 1200;
const H = 1800;

const covers = {
  "the-lantern-keeper": svgDoc(
    W, H,
    `${sky(W, H, "#0d1b2a", "#2a4f6e", "c1")}${stars([[160, 200], [620, 130, 3], [980, 300], [300, 520, 3], [860, 620, 2]])}
${moon(900, 440, 90)}${sea(W, H, 1260, "#14334a", "#2a5d7c")}${lighthouse(600, 1260, 760, true)}
${rect(0, 1260, W, 40, "#0a2233")}
<text x="600" y="1520" text-anchor="middle" font-family="Georgia, serif" font-size="128" fill="#fff3c4">The Lantern</text>
<text x="600" y="1670" text-anchor="middle" font-family="Georgia, serif" font-size="128" fill="#fff3c4">Keeper</text>`,
    "The Lantern Keeper, a lighthouse on a dark sea",
  ),
  "the-lamp-cat": svgDoc(
    W, H,
    `${rect(0, 0, W, H, "#fff6e6")}${sky(W, 900, "#bfe3ff", "#eaf7ff", "c2")}${cloud(180, 220, 1.2)}${cloud(780, 340, 0.9)}
${cat(600, 930, 2.6, "#e1892a")}${lantern(960, 1220, 1.6)}${lantern(240, 1300, 1.1)}
${rect(0, 1480, W, 320, "#7bbf7a")}
<text x="600" y="140" text-anchor="middle" font-family="Arial, sans-serif" font-size="34" fill="#8a4b00">A webtoon in three episodes</text>
<text x="600" y="1600" text-anchor="middle" font-family="Arial Black, Arial, sans-serif" font-size="150" fill="#2b2b2b">The Lamp</text>
<text x="600" y="1750" text-anchor="middle" font-family="Arial Black, Arial, sans-serif" font-size="150" fill="#2b2b2b">Cat</text>`,
    "The Lamp Cat, an orange cat beside two lanterns",
  ),
  "the-paper-boat": svgDoc(
    W, H,
    `${rect(0, 0, W, H, "#ffffff")}${rect(60, 60, W - 120, H - 120, "none", 'stroke="#111" stroke-width="16"')}
${circle(600, 760, 430, "#111")}${paperBoat(600, 980, 2.4, "#ffffff")}
${rect(0, 1280, W, 60, "#111")}
<text x="600" y="1500" text-anchor="middle" font-family="Arial Black, Arial, sans-serif" font-size="120" fill="#111">THE PAPER</text>
<text x="600" y="1650" text-anchor="middle" font-family="Arial Black, Arial, sans-serif" font-size="120" fill="#111">BOAT</text>`,
    "The Paper Boat, a manga cover with a paper boat",
  ),
  "pip-and-the-moon": svgDoc(
    W, H,
    `${sky(W, H, "#2f2a7a", "#ff9ecb", "c4")}${moon(600, 620, 220)}${stars([[140, 180, 6], [1010, 240, 5], [220, 980, 5], [960, 1000, 6], [600, 1400, 4]])}
${cat(600, 1140, 1.8, "#4d4a7e")}${rect(0, 1520, W, 280, "#7aa8ff")}
<text x="600" y="1700" text-anchor="middle" font-family="Georgia, serif" font-size="140" fill="#ffffff">Pip and the Moon</text>`,
    "Pip and the Moon, a cat looking up at a big moon",
  ),
  "tide-table": svgDoc(
    W, H,
    `${sky(W, H, "#f4efe1", "#dfe9ea", "c5")}${sea(W, H, 1180, "#7fb3c4", "#5f97ab")}
${poly([[240, 1180], [960, 1180], [600, 760]], "#c9d8d6", 'opacity="0.8"')}
<text x="600" y="560" text-anchor="middle" font-family="Georgia, serif" font-size="150" fill="#2b3b44">Tide Table</text>
<text x="600" y="680" text-anchor="middle" font-family="Georgia, serif" font-style="italic" font-size="60" fill="#2b3b44">Five short poems</text>`,
    "Tide Table, a grey sea under a pale sky",
  ),
  "the-lantern-ar": svgDoc(
    W, H,
    `${sky(W, H, "#1b2440", "#3a2f5c", "c6")}${stars([[180, 180], [900, 220, 3], [720, 520, 2], [340, 640, 3]])}
${lantern(600, 900, 3.2)}${rect(0, 1500, W, 300, "#101a30")}
<text x="600" y="1710" text-anchor="middle" font-family="Tahoma, Arial, sans-serif" font-size="150" fill="#ffd36b" direction="rtl">الفانوس</text>`,
    "A lantern in the dark, with its title in Arabic",
  ),
};

mkdirSync(out, { recursive: true });
const htmlFor = (svg) => `<!doctype html><html><head><meta charset="utf-8"><style>html,body{margin:0;padding:0;background:#000}svg{display:block}</style></head><body>${svg.replace(/<\?xml[^>]*>/, "")}</body></html>`;

for (const [name, svg] of Object.entries(covers)) {
  const svgPath = join(out, `${name}.svg`);
  const htmlPath = join(out, `${name}.html`);
  const pngPath = join(out, `${name}.png`);
  writeFileSync(svgPath, svg);
  writeFileSync(htmlPath, htmlFor(svg));
  execFileSync(CHROME, [
    "--headless=new",
    "--disable-gpu",
    "--hide-scrollbars",
    `--window-size=${W},${H}`,
    "--default-background-color=00000000",
    `--screenshot=${pngPath}`,
    pathToFileURL(htmlPath).href,
  ], { stdio: "ignore" });
  console.log(existsSync(pngPath) ? "wrote" : "FAILED", pngPath);
}
