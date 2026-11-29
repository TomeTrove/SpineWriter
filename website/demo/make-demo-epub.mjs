// Builds demo/the-lantern-keeper.epub: an original, fictional book used for the site's screenshots.
// Run with: node demo/make-demo-epub.mjs   (from the website folder). Needs no dependencies.
import { deflateRawSync, crc32 } from "node:zlib";
import { writeFileSync, readFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, "the-lantern-keeper.epub");

const container = `<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>
`;

const opf = `<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="book-id">urn:uuid:6f1d2a4e-3b7c-4c1a-9d52-0e8f5b7a1c33</dc:identifier>
    <dc:title>The Lantern Keeper</dc:title>
    <dc:creator>Ada Example</dc:creator>
    <dc:language>en</dc:language>
    <dc:publisher>Sample Press</dc:publisher>
    <dc:description>A keeper tends a lighthouse that no ship has needed for years.</dc:description>
    <meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="c1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="c2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
    <item id="c3" href="text/ch3.xhtml" media-type="application/xhtml+xml"/>
    <item id="css" href="style.css" media-type="text/css"/>
    <item id="cover-img" href="images/cover.png" media-type="image/png" properties="cover-image"/>
  </manifest>
  <spine>
    <itemref idref="c1"/>
    <itemref idref="c2"/>
    <itemref idref="c3"/>
  </spine>
</package>
`;

const nav = `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
  <head><title>Contents</title></head>
  <body>
    <nav epub:type="toc">
      <ol>
        <li><a href="text/ch1.xhtml">The Lighthouse</a></li>
        <li><a href="text/ch2.xhtml">A Letter from the Harbour</a></li>
        <li><a href="text/ch3.xhtml">The Last Lamp</a></li>
      </ol>
    </nav>
  </body>
</html>
`;

const css = `body {
  font-family: Georgia, serif;
  line-height: 1.5;
  margin: 5%;
}
h1 {
  text-align: center;
  margin-top: 2em;
}
p {
  text-indent: 1.2em;
  margin: 0 0 0.6em;
}
`;

function chapter(title, paragraphs, extra = "") {
  const body = paragraphs.map((p) => `    <p>${p}</p>`).join("\n");
  return `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <head>
    <title>${title}</title>
    <link rel="stylesheet" type="text/css" href="../style.css"/>
  </head>
  <body>
    <h1>${title}</h1>
${body}${extra ? "\n" + extra : ""}
  </body>
</html>
`;
}

const ch1 = chapter("The Lighthouse", [
  "The tower stood at the end of the breakwater, grey and patient, its lamp dark for longer than anyone in the village could remember.",
  "Mara climbed its one hundred and twelve steps every evening, not to light the lamp but to check the glass, the brass and the long quiet stairs.",
  "She had been told the light was no longer needed. She kept it clean anyway, because a lamp that is ready is a promise that someone is still watching the sea.",
], `    <p>The letter that came in the spring is in the next chapter, <a href="ch2.xhtml">A Letter from the Harbour</a>.</p>`);

const ch2 = chapter("A Letter from the Harbour", [
  "The letter was written in pencil on the back of a tide table. It asked whether the lighthouse might be lit again for one night only.",
  "A boat was coming home late, the writer said, and the harbour mouth was hard to find in fog. Nobody had thought to ask the keeper before.",
  "Mara read it twice at the kitchen table, then folded it into her coat and went down to the lamp room with a box of matches.",
]);

const ch3 = chapter("The Last Lamp", [
  "The wick caught slowly, then all at once. For the first time in years the beam swept across the water and touched the fog like a hand.",
  "Out in the dark a small light answered from the channel, and then another, and then the boats came in one by one under the tower.",
  "Mara stayed at the glass until dawn. In the morning she wrote a reply on the back of the same tide table and left it on the harbour wall.",
]);

// A plain cover: a dark tile, a lamp and the title, drawn as an SVG and rasterised with Edge in the build notes.
const cover = readFileSync(join(here, "cover.png"));

const files = [
  ["mimetype", Buffer.from("application/epub+zip"), true],
  ["META-INF/container.xml", Buffer.from(container)],
  ["OEBPS/content.opf", Buffer.from(opf)],
  ["OEBPS/nav.xhtml", Buffer.from(nav)],
  ["OEBPS/style.css", Buffer.from(css)],
  ["OEBPS/text/ch1.xhtml", Buffer.from(ch1)],
  ["OEBPS/text/ch2.xhtml", Buffer.from(ch2)],
  ["OEBPS/text/ch3.xhtml", Buffer.from(ch3)],
  ["OEBPS/images/cover.png", cover, false, true],
];

// Minimal ZIP writer: mimetype first and stored, everything else deflated, except images (already compressed).
function zip(entries) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const [name, data, stored] of entries) {
    const nameBuf = Buffer.from(name, "utf8");
    const method = stored ? 0 : 8;
    const body = method === 0 ? data : deflateRawSync(data);
    const crc = crc32(data);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6);
    local.writeUInt16LE(method, 8);
    local.writeUInt32LE(0, 10);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(body.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    locals.push(local, nameBuf, body);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0x0800, 8);
    central.writeUInt16LE(method, 10);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(body.length, 20);
    central.writeUInt32LE(data.length, 24);
    central.writeUInt16LE(nameBuf.length, 28);
    central.writeUInt32LE(offset, 42);
    centrals.push(central, nameBuf);
    offset += local.length + nameBuf.length + body.length;
  }
  const centralBuf = Buffer.concat(centrals);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(centralBuf.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, centralBuf, end]);
}

mkdirSync(here, { recursive: true });
writeFileSync(out, zip(files.map(([name, data, stored, precompressed]) => [name, data, Boolean(stored) || Boolean(precompressed)])));
console.log("wrote", out);
