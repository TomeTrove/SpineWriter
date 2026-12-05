// The Lamp Cat: a webtoon in three episodes. Each panel is its own SVG, stacked full width on its page.
import { buildEpub, esc } from "./lib/epub.mjs";
import { svgDoc, sky, rect, circle, poly, cat, person, lantern, bubble, caption, moon, stars, sea, lighthouse, cloud, ground } from "./lib/art.mjs";

const W = 800;
const H = 1000;

/** The panel scenes. Each returns the SVG body for one panel. */
const scene = {
  attic: (lit = false) => `${rect(0, 0, W, H, "#5a4636")}${rect(0, 0, W, 420, "#6e5844")}
${rect(120, 110, 180, 200, "#8fb7c9", 'stroke="#2d2118" stroke-width="10"')}${rect(90, 740, W - 180, 260, "#4a3626")}
${[0, 1, 2, 3].map((i) => rect(180 + i * 120, 160, 6, 120, "#2d2118")).join("")}
${lit ? `${circle(420, 500, 280, "#ffd36b", 'opacity="0.16"')}` : ""}
${lantern(420, 560, 2.4)}
${rect(560, 720, 170, 90, "#8c6a4f", 'rx="8"')}`,
  room: () => `${rect(0, 0, W, H, "#e9d8bd")}${rect(0, 700, W, 300, "#b98d63")}
${rect(520, 160, 200, 260, "#9ccde0", 'stroke="#5b4630" stroke-width="12"')}
${rect(0, 230, 240, 8, "#8c6a4f")}${rect(40, 430, 120, 220, "#8c6a4f", 'rx="6"')}`,
  night: () => `${sky(W, H, "#0b1d33", "#1f3d60", "n1")}${stars([[120, 120], [640, 90, 3], [720, 300], [200, 360, 3], [520, 200, 2]])}
${moon(640, 220, 70)}${rect(0, 780, W, 220, "#1c2e3c")}${poly([[0, 780], [260, 640], [520, 780]], "#162634")}`,
  storm: () => `${sky(W, H, "#1b2330", "#37445a", "s1")}${cloud(120, 160, 1.6, "#3b4658")}${cloud(520, 110, 1.3, "#3b4658")}
${poly([[420, 300], [340, 460], [400, 460], [360, 580], [470, 420], [410, 420]], "#ffe88a")}
${Array.from({ length: 26 }, (_, i) => `<line x1="${(i * 97) % W}" y1="${(i * 61) % H}" x2="${((i * 97) % W) - 18}" y2="${((i * 61) % H) + 60}" stroke="#9fb3c8" stroke-width="3" opacity="0.6"/>`).join("")}
${sea(W, H, 760, "#1f4960", "#3b7491")}`,
  harbour: (sunny = false) => `${sky(W, 600, sunny ? "#bfe3ff" : "#2a3d55", sunny ? "#eaf7ff" : "#4d6a86", "h1")}${sea(W, H, 560, "#2a5d7c", "#3e7aa0")}
${lighthouse(620, 560, 420, true)}${rect(0, 600, W, 400, "#2a5d7c")}`,
  cliff: () => `${sky(W, H, "#f4c58a", "#f9e4c4", "c1")}${sea(W, H, 680, "#2a5d7c", "#3e7aa0")}${poly([[0, 680], [300, 560], [800, 700], [800, 1000], [0, 1000]], "#6e8a4a")}`,
};

/** The cast, drawn at a position in a panel. */
const actors = {
  cat: (x, y, s = 1.4, color = "#e1892a") => cat(x, y, s, color),
  mara: (x, y, s = 0.9, face = "neutral") => person(x, y, s, { coat: "#7a4a2a", face, hair: "#2b1d14" }),
  tomas: (x, y, s = 0.9, face = "neutral") => person(x, y, s, { coat: "#2f6f8f", face, hair: "#5a3b1e" }),
};

/** Each panel: an alt text, and the function that draws it. */
const EPISODES = [
  {
    title: "Episode 1: The Attic",
    panels: [
      { alt: "An orange cat sits in a dusty attic beside a small window.", draw: () => `${scene.attic(false)}${actors.cat(250, 720, 1.5)}` },
      { alt: "The cat sniffs a dented brass lantern on a wooden chest.", draw: () => `${scene.attic(false)}${actors.cat(180, 720, 1.1)}${bubble(430, 120, "Hm. This smells of oil and old matches.", { tx: 300, ty: 620, chars: 18 })}` },
      { alt: "The cat bats the lantern with a paw. It rolls off the chest.", draw: () => `${scene.attic(false)}${actors.cat(230, 720, 1.1)}${bubble(470, 120, "Oops.", { tx: 380, ty: 600, chars: 14 })}` },
      { alt: "The lantern lies on the floor. A spark appears in its glass.", draw: () => `${scene.attic(false)}${circle(430, 560, 14, "#fff3c4")}${actors.cat(230, 720, 1.1)}` },
      { alt: "The lantern glows warm gold, lighting the whole attic.", draw: () => `${scene.attic(true)}${actors.cat(230, 720, 1.1)}` },
      { alt: "The cat's eyes reflect the light. It looks very pleased with itself.", draw: () => `${scene.attic(true)}${actors.cat(300, 700, 1.3)}${bubble(470, 180, "Well, that is interesting.", { tx: 380, ty: 640, chars: 16 })}` },
      { alt: "A small wooden door creaks open at the far end of the attic.", draw: () => `${scene.attic(true)}${rect(640, 380, 120, 260, "#2d2118")}${actors.cat(260, 720, 1.1)}` },
      { alt: "Through the door, a narrow stair leads down into the dark.", draw: () => `${rect(0, 0, W, H, "#1c1410")}${rect(300, 0, 200, 1000, "#3a2a1e")}${poly([[300, 600], [500, 600], [500, 1000], [300, 1000]], "#2d2118")}${lantern(400, 400, 1.2)}` },
      { alt: "The cat walks down the stair with its tail held high.", draw: () => `${rect(0, 0, W, H, "#1c1410")}${lantern(400, 260, 1)}${actors.cat(400, 780, 1.6)}` },
      { alt: "The cat reaches the bottom step. A boy is asleep in a chair.", draw: () => `${scene.room()}${actors.tomas(600, 520, 0.9, "neutral")}${actors.cat(180, 780, 1.4)}` },
      { alt: "The cat sits beside the chair and begins to purr.", draw: () => `${scene.room()}${actors.tomas(600, 520, 0.9, "smile")}${actors.cat(230, 780, 1.4)}${bubble(40, 120, "Purr purr.", { tx: 180, ty: 600, chars: 14 })}` },
      { alt: "Title card: episode 1 is over, and a lantern is lit at the window.", draw: () => `${scene.night()}${lantern(400, 520, 2.2)}${caption(120, 120, "Next time: the storm comes in from the sea.", { chars: 26, size: 36 })}` },
    ],
  },
  {
    title: "Episode 2: The Storm",
    panels: [
      { alt: "A grey sky over a rough sea, with dark clouds and a sharp wind.", draw: () => scene.storm() },
      { alt: "Rain falls across the harbour wall. The cat stands on the sill, looking out.", draw: () => `${scene.room()}${rect(0, 0, W, H, "#1f2a38", 'opacity="0.45"')}${actors.cat(360, 760, 1.5, "#e1892a")}` },
      { alt: "Tomas runs along the wet quay with a torch.", draw: () => `${scene.storm()}${actors.tomas(360, 700, 1.1, "worried")}${circle(560, 640, 30, "#ffe88a", 'opacity="0.6"')}` },
      { alt: "Mara is at the tower window, a lantern in her hands.", draw: () => `${scene.harbour(false)}${actors.mara(480, 620, 0.9, "worried")}${lantern(340, 620, 1.2)}` },
      { alt: "The cat leaps from the sill onto the lamp room floor.", draw: () => `${scene.harbour(false)}${actors.cat(180, 720, 1.2)}${bubble(360, 120, "Not without me.", { tx: 240, ty: 640, chars: 14 })}` },
      { alt: "The lamp catches. Its beam sweeps across the storm.", draw: () => `${scene.harbour(false)}${poly([[620, 260], [0, 80], [0, 240]], "#fff3c4", 'opacity="0.35"')}${actors.mara(480, 620, 0.9, "smile")}` },
      { alt: "Far out at sea, a small boat rides the waves toward the beam.", draw: () => `${scene.storm()}${poly([[460, 700], [560, 690], [520, 740]], "#8a4b2a")}${rect(440, 690, 150, 14, "#c9a46a")}${circle(380, 260, 120, "#ffe88a", 'opacity="0.12"')}` },
      { alt: "The boat's sail is torn. A voice calls out across the water.", draw: () => `${scene.storm()}${poly([[480, 700], [560, 690], [520, 740]], "#8a4b2a")}${bubble(120, 120, "Keep the light on!", { tx: 470, ty: 680, chars: 14 })}` },
      { alt: "Mara holds the lantern higher, her hair wet with spray.", draw: () => `${scene.harbour(false)}${actors.mara(480, 620, 0.9, "neutral")}${lantern(360, 540, 1.6)}` },
      { alt: "The cat sits on the rail, ears flat against the wind.", draw: () => `${scene.storm()}${actors.cat(400, 740, 1.6)}` },
      { alt: "The boat turns and follows the beam home.", draw: () => `${scene.harbour(false)}${poly([[420, 720], [520, 710], [470, 760]], "#8a4b2a")}${poly([[0, 240], [620, 260], [0, 80]], "#fff3c4", 'opacity="0.3"')}` },
      { alt: "Title card: the boat is safe, and the storm is passing.", draw: () => `${scene.night()}${caption(120, 120, "Next time: morning, and a letter.", { chars: 26, size: 36 })}` },
    ],
  },
  {
    title: "Episode 3: The Return",
    panels: [
      { alt: "A bright morning. Gulls circle over a calm harbour.", draw: () => scene.cliff() },
      { alt: "The cat walks along the cliff path, tail up, a little wet.", draw: () => `${scene.cliff()}${actors.cat(340, 760, 1.5)}` },
      { alt: "Tomas waves from the boat shed doorway.", draw: () => `${scene.cliff()}${actors.tomas(560, 660, 0.9, "smile")}${bubble(120, 140, "You made it!", { tx: 480, ty: 620, chars: 14 })}` },
      { alt: "Inside the shed, a half-built boat rests on its frame.", draw: () => `${rect(0, 0, W, H, "#c9a57a")}${rect(60, 620, 680, 60, "#8c6a4f")}${poly([[120, 620], [680, 620], [420, 420]], "#e9d8bd")}${actors.cat(180, 720, 1.2)}` },
      { alt: "Pell sits by the stove with a basket of fish.", draw: () => `${rect(0, 0, W, H, "#c9a57a")}${actors.mara(400, 540, 0.9, "smile")}${circle(640, 760, 60, "#8c6a4f")}` },
      { alt: "Tomas's father wraps a blanket around his shoulders.", draw: () => `${rect(0, 0, W, H, "#c9a57a")}${actors.tomas(260, 560, 0.9, "smile")}${actors.mara(560, 560, 0.9, "smile")}` },
      { alt: "The cat curls up on a pile of rope and closes its eyes.", draw: () => `${rect(0, 0, W, H, "#c9a57a")}${actors.cat(400, 820, 1.6)}` },
      { alt: "Mara takes a pencil from her pocket and begins to write.", draw: () => `${rect(0, 0, W, H, "#e9d8bd")}${rect(180, 280, 440, 320, "#fff8e1", 'stroke="#111" stroke-width="4"')}${actors.mara(640, 620, 0.9, "neutral")}` },
      { alt: "On the page, one line: the lamp will be lit at dusk.", draw: () => `${rect(0, 0, W, H, "#e9d8bd")}${caption(200, 300, "The lamp will be lit at dusk.", { chars: 20, size: 40 })}` },
      { alt: "Dusk falls on the village. Windows glow along the harbour.", draw: () => `${scene.night()}${rect(120, 600, 80, 120, "#ffd36b")}${rect(260, 620, 80, 120, "#ffd36b")}${rect(420, 590, 80, 120, "#ffd36b")}${lantern(640, 300, 1.4)}` },
      { alt: "The lighthouse lamp comes on, far above the village.", draw: () => `${scene.night()}${lighthouse(620, 780, 520, true)}` },
      { alt: "The cat sits at the foot of the tower, looking up at the light.", draw: () => `${scene.night()}${lighthouse(620, 780, 520, true)}${actors.cat(180, 800, 1.5)}` },
      { alt: "The end. A small cat and a bright tower, side by side under the stars.", draw: () => `${scene.night()}${lighthouse(620, 780, 520, true)}${actors.cat(180, 800, 1.5)}${caption(120, 110, "The end.", { chars: 20, size: 56 })}` },
    ],
  },
];

export function buildWebtoon(cover) {
  const pages = [];
  const contents = [];
  const assets = [];
  EPISODES.forEach((episode, e) => {
    const n = e + 1;
    const body = [];
    episode.panels.forEach((panel, p) => {
      const href = `images/ep${n}-${String(p + 1).padStart(2, "0")}.svg`;
      assets.push({ href, data: svgDoc(W, H, panel.draw(), panel.alt) });
      body.push(`    <div class="panel"><img src="../${href}" alt="${esc(panel.alt)}" width="${W}" height="${H}"/></div>`);
    });
    const href = `text/episode${n}.xhtml`;
    pages.push({ href, title: episode.title, body: `    <h1>${esc(episode.title)}</h1>\n${body.join("\n")}` });
    contents.push({ title: episode.title, href });
  });

  return buildEpub({
    id: "urn:uuid:8a1f2c3d-4e5b-4a6c-9d7e-1f2a3b4c5d6e",
    title: "The Lamp Cat",
    creator: "Ada Example",
    language: "en",
    description: "A cat finds a lantern in an attic and helps keep a lighthouse lit through a storm.",
    modified: "2026-01-01T00:00:00Z",
    css: `body { font-family: Arial, sans-serif; margin: 0; }
h1 { font-size: 1.2em; text-align: center; margin: 1.2em 0; }
.panel { margin: 0; line-height: 0; }
.panel img { width: 100%; height: auto; display: block; }
`,
    cover: { href: "images/cover.png", data: cover },
    assets,
    pages: [
      { href: "cover.xhtml", title: "Cover", body: `    <div style="text-align:center"><img src="images/cover.png" alt="The Lamp Cat, an orange cat beside two lanterns" style="max-width:100%;max-height:100vh"/></div>` },
      ...pages,
    ],
    contents,
  });
}
