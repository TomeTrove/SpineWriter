// Flat illustrations drawn as SVG, for the comic samples. Each function returns SVG markup in a
// coordinate space the caller chooses. Simple shapes on purpose: they are small and consistent.
import { esc } from "./epub.mjs";

/** A complete SVG document of the given size. `body` is the inner markup. */
export function svgDoc(width, height, body, label = "") {
  return `<?xml version="1.0" encoding="utf-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" role="img" aria-label="${esc(label)}">
${body}
</svg>
`;
}

/** A vertical gradient rectangle. */
export function sky(w, h, top, bottom, id = "sky") {
  return `<defs><linearGradient id="${id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${top}"/><stop offset="1" stop-color="${bottom}"/></linearGradient></defs>
<rect x="0" y="0" width="${w}" height="${h}" fill="url(#${id})"/>`;
}

export function rect(x, y, w, h, fill, extra = "") {
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${fill}" ${extra}/>`;
}

export function circle(cx, cy, r, fill, extra = "") {
  return `<circle cx="${cx}" cy="${cy}" r="${r}" fill="${fill}" ${extra}/>`;
}

export function poly(points, fill, extra = "") {
  return `<polygon points="${points.map((p) => p.join(",")).join(" ")}" fill="${fill}" ${extra}/>`;
}

/** Sea from y to the bottom, with simple wave lines. */
export function sea(w, h, y, color = "#2a5d7c", wave = "#3e7aa0") {
  let waves = "";
  for (let i = 0; i < 6; i++) {
    const wy = y + 30 + i * ((h - y) / 7);
    waves += `<path d="M ${20 + (i % 2) * 40} ${wy} q 30 -10 60 0 t 60 0 t 60 0" stroke="${wave}" stroke-width="4" fill="none" opacity="0.7"/>`;
  }
  return `${rect(0, y, w, h - y, color)}${waves}`;
}

/** A moon with a soft halo. */
export function moon(cx, cy, r) {
  return `${circle(cx, cy, r * 1.9, "#fff3c4", 'opacity="0.18"')}${circle(cx, cy, r, "#fff3c4")}`;
}

/** Small stars at the given points. */
export function stars(points) {
  return points.map(([x, y, r = 2]) => circle(x, y, r, "#ffffff", 'opacity="0.85"')).join("");
}

/** A lighthouse: a tapering tower, a lit lamp room (when lit) and a beam. */
export function lighthouse(x, baseY, height, lit = true) {
  const top = baseY - height;
  const w = height * 0.22;
  let beam = "";
  if (lit) {
    beam = `<polygon points="${x},${top + height * 0.12} ${x + 700},${top - 40} ${x + 700},${top + 170}" fill="#fff3c4" opacity="0.28"/>`;
  }
  return `${beam}
${poly([[x - w, baseY], [x + w, baseY], [x + w * 0.62, top + height * 0.12], [x - w * 0.62, top + height * 0.12]], "#f2f2ef")}
${rect(x - w * 0.62, top + height * 0.12 - 4, w * 1.24, 14, "#c94a3a")}
${rect(x - w * 0.5, top + height * 0.22, w, 12, "#c94a3a")}
${rect(x - w * 0.7, top, w * 1.4, height * 0.12, lit ? "#fff3c4" : "#6e7f8a")}
${poly([[x - w * 0.8, top], [x + w * 0.8, top], [x, top - height * 0.1]], "#c94a3a")}`;
}

/** A simple cat sitting, facing the viewer. Scale 1 is about 120px tall. */
export function cat(x, y, s = 1, color = "#3a3a44") {
  return `<g transform="translate(${x} ${y}) scale(${s})">
${ellipse(0, 0, 46, 58, color)}
${poly([[-40, -30], [-20, -88], [-4, -40]], color)}
${poly([[40, -30], [20, -88], [4, -40]], color)}
${circle(-17, -22, 6, "#ffd36b")}${circle(17, -22, 6, "#ffd36b")}
${circle(-17, -22, 2, "#111")}${circle(17, -22, 2, "#111")}
${poly([[0, -8], [-5, 0], [5, 0]], "#e88f8f")}
<path d="M 44 36 q 30 -10 36 -48" stroke="${color}" stroke-width="10" fill="none" stroke-linecap="round"/>
</g>`;
}

export function ellipse(cx, cy, rx, ry, fill, extra = "") {
  return `<ellipse cx="${cx}" cy="${cy}" rx="${rx}" ry="${ry}" fill="${fill}" ${extra}/>`;
}

/** A simple person standing: head, body, legs. Scale 1 is about 260px tall. */
export function person(x, y, s = 1, { coat = "#8a4b2a", skin = "#f1c9a0", hair = "#2b1d14", face = "neutral" } = {}) {
  const mouth = face === "smile" ? `<path d="M -10 44 q 10 10 20 0" stroke="#7a3b2a" stroke-width="3" fill="none"/>` : face === "worried" ? `<path d="M -10 52 q 10 -8 20 0" stroke="#7a3b2a" stroke-width="3" fill="none"/>` : `<path d="M -8 50 h 16" stroke="#7a3b2a" stroke-width="3"/>`;
  return `<g transform="translate(${x} ${y}) scale(${s})">
${rect(-20, 120, 14, 110, "#33364a")}${rect(6, 120, 14, 110, "#33364a")}
${rect(-40, 40, 80, 100, coat, 'rx="18"')}
${rect(-64, 52, 22, 80, coat, 'rx="11"')}${rect(42, 52, 22, 80, coat, 'rx="11"')}
${circle(0, 0, 40, skin)}
<path d="M -42 -6 q 4 -46 42 -42 q 40 -4 42 42 q -18 -26 -42 -28 q -26 2 -42 28 z" fill="${hair}"/>
${circle(-14, 10, 4, "#222")}${circle(14, 10, 4, "#222")}
${mouth}
</g>`;
}

/** A paper boat, floating. Scale 1 is about 200px wide. */
export function paperBoat(x, y, s = 1, color = "#f4ecd8") {
  return `<g transform="translate(${x} ${y}) scale(${s})">
${poly([[-100, 0], [100, 0], [70, 44], [-70, 44]], "#b8862f")}
${poly([[-80, 0], [80, 0], [0, -92]], color)}
${poly([[0, -92], [0, 0], [80, 0]], "#e7dcc0")}
</g>`;
}

/** A lantern with a glow. Scale 1 is about 90px tall. */
export function lantern(x, y, s = 1) {
  return `<g transform="translate(${x} ${y}) scale(${s})">
${circle(0, 0, 90, "#ffd36b", 'opacity="0.18"')}
${rect(-14, -58, 28, 10, "#3a3a44")}
${rect(-26, -48, 52, 92, "#ffd36b", 'rx="8"')}${rect(-18, -40, 36, 76, "#fff3c4", 'rx="6"')}
${rect(-30, 44, 60, 10, "#3a3a44")}
</g>`;
}

/** A cloud made of overlapping circles. */
export function cloud(x, y, s = 1, color = "#ffffff") {
  return `<g transform="translate(${x} ${y}) scale(${s})" opacity="0.92">
${circle(0, 0, 40, color)}${circle(44, -14, 52, color)}${circle(96, 0, 40, color)}${rect(-40, 0, 136, 40, color)}
</g>`;
}

/** The ground at the bottom with a simple path. */
export function ground(w, h, y, color = "#2d4a2f") {
  return rect(0, y, w, h - y, color);
}

/** Wraps text onto lines of at most `chars` characters. Returns the lines. */
export function wrap(text, chars) {
  const words = text.split(/\s+/);
  const lines = [];
  let line = "";
  for (const word of words) {
    if ((line + " " + word).trim().length > chars) {
      lines.push(line.trim());
      line = word;
    } else {
      line = (line + " " + word).trim();
    }
  }
  if (line) lines.push(line);
  return lines;
}

/** A speech bubble with its text and a tail pointing at (tx, ty). Position is the top left. */
export function bubble(x, y, text, { tx, ty, chars = 22, size = 30, font = "Comic Sans MS, Arial, sans-serif" } = {}) {
  const lines = wrap(text, chars);
  const lineH = size * 1.3;
  const w = Math.max(...lines.map((l) => l.length)) * size * 0.56 + 40;
  const h = lines.length * lineH + 26;
  const tail = tx !== undefined ? `<polygon points="${x + 40},${y + h - 2} ${x + 70},${y + h - 2} ${tx},${ty}" fill="#ffffff" stroke="#111" stroke-width="3" stroke-linejoin="round"/>` : "";
  const texts = lines
    .map((l, i) => `<text x="${x + w / 2}" y="${y + 18 + size + i * lineH}" text-anchor="middle" font-family="${font}" font-size="${size}" fill="#111">${esc(l)}</text>`)
    .join("");
  return `${tail}<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="22" fill="#ffffff" stroke="#111" stroke-width="3"/>${texts}`;
}

/** A caption box at the top of a panel. */
export function caption(x, y, text, { chars = 40, size = 28, width } = {}) {
  const lines = wrap(text, chars);
  const lineH = size * 1.3;
  const w = width ?? Math.max(...lines.map((l) => l.length)) * size * 0.56 + 36;
  const h = lines.length * lineH + 22;
  const texts = lines
    .map((l, i) => `<text x="${x + 18}" y="${y + 14 + size + i * lineH}" font-family="Georgia, serif" font-size="${size}" fill="#111">${esc(l)}</text>`)
    .join("");
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#fff8e1" stroke="#111" stroke-width="2"/>${texts}`;
}

/** A panel border (manga, comics). */
export function panelBorder(x, y, w, h, color = "#111", width = 6) {
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${color}" stroke-width="${width}"/>`;
}

/** A screentone pattern for manga shading. Define once per document, then use fill="url(#tone)". */
export function screentone(id = "tone", size = 8, color = "#111") {
  return `<pattern id="${id}" width="${size}" height="${size}" patternUnits="userSpaceOnUse"><circle cx="${size / 2}" cy="${size / 2}" r="${size / 4}" fill="${color}"/></pattern>`;
}

/** A simple speed-line burst from a point. */
export function speedLines(cx, cy, count, length, color = "#111") {
  let out = "";
  for (let i = 0; i < count; i++) {
    const a = (i / count) * Math.PI * 2;
    out += `<line x1="${cx + Math.cos(a) * 120}" y1="${cy + Math.sin(a) * 120}" x2="${cx + Math.cos(a) * (120 + length)}" y2="${cy + Math.sin(a) * (120 + length)}" stroke="${color}" stroke-width="4"/>`;
  }
  return out;
}
