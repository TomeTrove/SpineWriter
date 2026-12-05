// Builds a review sheet of the comic artwork (for checking it by eye). Not part of the site.
import fs from "node:fs";
import path from "node:path";
const sets = { webtoon: "x/the-lamp-cat/OEBPS/images", manga: "x/the-paper-boat/OEBPS/images", picture: "x/pip-and-the-moon/OEBPS/images" };
let html = '<!doctype html><html><head><meta charset="utf-8"><style>body{margin:0;background:#888;font-family:Arial}h2{color:#fff;margin:8px}.grid{display:flex;flex-wrap:wrap;gap:6px;padding:6px}.grid img{height:300px;background:#fff}</style></head><body>';
for (const [name, dir] of Object.entries(sets)) {
  html += `<h2>${name}</h2><div class="grid">`;
  for (const f of fs.readdirSync(dir).filter((f) => f.endsWith(".svg")).sort()) {
    const abs = path.resolve(dir, f).split(path.sep).join("/");
    html += `<img src="file:///${abs}">`;
  }
  html += "</div>";
}
fs.writeFileSync("review.html", html + "</body></html>");
console.log("ok");
