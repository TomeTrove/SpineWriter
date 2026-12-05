// Writes an EPUB 3 file from a description of its parts. Shared by the sample generators.
import { zip } from "./zip.mjs";

const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
export { esc };

const CONTAINER = `<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>
`;

/** The media type of a file, from its extension. */
function mediaType(name) {
  const ext = name.split(".").pop().toLowerCase();
  return (
    { xhtml: "application/xhtml+xml", css: "text/css", svg: "image/svg+xml", png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", ncx: "application/x-dtbncx+xml", ttf: "font/ttf" }[ext] ??
    "application/octet-stream"
  );
}

/**
 * @param {object} book
 * @param {string} book.id              a stable identifier (a UUID URN)
 * @param {string} book.title
 * @param {string} book.creator
 * @param {string} book.language        e.g. "en" or "ar"
 * @param {string} [book.description]
 * @param {string} [book.direction]     "rtl" for right-to-left books (sets page-progression-direction)
 * @param {boolean} [book.fixed]        true for a fixed-layout book (pre-paginated)
 * @param {string} [book.css]           the stylesheet, written as OEBPS/style.css
 * @param {{href:string,data:Buffer,alt?:string}} [book.cover]  a cover image (PNG or JPEG), at OEBPS/<href>
 * @param {{href:string,title:string,body:string,properties?:string,viewport?:string}[]} book.pages
 *        each page is an XHTML document body (the text inside <body>), written at OEBPS/<href>
 * @param {{href:string,data:Buffer}[]} [book.assets]  other files (SVG or PNG images), at OEBPS/<href>
 * @param {{title:string,href:string,children?:object[]}[]} book.contents  the table of contents (may be nested)
 * @param {string} book.modified        ISO time for dcterms:modified
 */
export function buildEpub(book) {
  const fixed = Boolean(book.fixed);
  const pageProgression = book.direction === "rtl" ? "rtl" : null;
  const itemsXml = [];
  const spineXml = [];
  const pages = book.pages.map((p, i) => ({ ...p, id: `p${i + 1}` }));

  itemsXml.push(`    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>`);
  itemsXml.push(`    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>`);
  if (book.css) itemsXml.push(`    <item id="css" href="style.css" media-type="text/css"/>`);
  if (book.cover) {
    itemsXml.push(
      `    <item id="cover-img" href="${esc(book.cover.href)}" media-type="${mediaType(book.cover.href)}" properties="cover-image"/>`,
    );
  }
  for (const a of book.assets ?? []) {
    const id = a.href.replace(/[^A-Za-z0-9]+/g, "-").replace(/^-|-$/g, "");
    itemsXml.push(`    <item id="${id}" href="${esc(a.href)}" media-type="${mediaType(a.href)}"/>`);
  }
  for (const p of pages) {
    const props = [p.properties].filter(Boolean).join(" ");
    itemsXml.push(
      `    <item id="${p.id}" href="${esc(p.href)}" media-type="application/xhtml+xml"${props ? ` properties="${props}"` : ""}/>`,
    );
    spineXml.push(`    <itemref idref="${p.id}"/>`);
  }

  const metaXml = [
    `    <dc:identifier id="book-id">${esc(book.id)}</dc:identifier>`,
    `    <dc:title>${esc(book.title)}</dc:title>`,
    `    <dc:creator>${esc(book.creator)}</dc:creator>`,
    `    <dc:language>${esc(book.language)}</dc:language>`,
  ];
  if (book.description) metaXml.push(`    <dc:description>${esc(book.description)}</dc:description>`);
  metaXml.push(`    <meta property="dcterms:modified">${esc(book.modified)}</meta>`);
  if (book.cover) metaXml.push(`    <meta name="cover" content="cover-img"/>`);
  if (fixed) {
    metaXml.push(`    <meta property="rendition:layout">pre-paginated</meta>`);
    metaXml.push(`    <meta property="rendition:spread">none</meta>`);
  }

  const opf = `<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
${metaXml.join("\n")}
  </metadata>
  <manifest>
${itemsXml.join("\n")}
  </manifest>
  <spine toc="ncx"${pageProgression ? ` page-progression-direction="${pageProgression}"` : ""}>
${spineXml.join("\n")}
  </spine>
</package>
`;

  const navItems = (items, indent) =>
    items
      .map((it) => {
        const kids = it.children?.length ? `\n${indent}  <ol>\n${navItems(it.children, indent + "    ")}\n${indent}  </ol>` : "";
        return `${indent}<li><a href="${esc(it.href)}">${esc(it.title)}</a>${kids}</li>`;
      })
      .join("\n");
  const nav = `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"${book.direction === "rtl" ? ` dir="rtl"` : ""}>
  <head><title>Contents</title></head>
  <body>
    <nav epub:type="toc">
      <ol>
${navItems(book.contents, "        ")}
      </ol>
    </nav>
  </body>
</html>
`;

  let playOrder = 0;
  const ncxPoints = (items) =>
    items
      .map((it) => {
        playOrder += 1;
        const order = playOrder;
        const kids = it.children?.length ? ncxPoints(it.children) : "";
        return `    <navPoint id="np-${order}" playOrder="${order}"><navLabel><text>${esc(it.title)}</text></navLabel><content src="${esc(it.href)}"/>${kids}</navPoint>`;
      })
      .join("\n");
  const ncx = `<?xml version="1.0" encoding="utf-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head><meta name="dtb:uid" content="${esc(book.id)}"/></head>
  <docTitle><text>${esc(book.title)}</text></docTitle>
  <navMap>
${ncxPoints(book.contents)}
  </navMap>
</ncx>
`;

  const pageXhtml = (p) => {
    const vp = p.viewport ? `\n    <meta name="viewport" content="${esc(p.viewport)}"/>` : "";
    const css = book.css ? `\n    <link rel="stylesheet" type="text/css" href="${relativeTo(p.href, "style.css")}"/>` : "";
    const dir = book.direction === "rtl" ? ` dir="rtl"` : "";
    return `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="${esc(book.language)}" lang="${esc(book.language)}"${dir}>
  <head>
    <title>${esc(p.title)}</title>${vp}${css}
  </head>
  <body>
${p.body}
  </body>
</html>
`;
  };

  const files = [
    ["mimetype", Buffer.from("application/epub+zip"), true],
    ["META-INF/container.xml", Buffer.from(CONTAINER)],
    ["OEBPS/content.opf", Buffer.from(opf)],
    ["OEBPS/nav.xhtml", Buffer.from(nav)],
    ["OEBPS/toc.ncx", Buffer.from(ncx)],
  ];
  if (book.css) files.push(["OEBPS/style.css", Buffer.from(book.css)]);
  if (book.cover) files.push([`OEBPS/${book.cover.href}`, book.cover.data, true]);
  for (const a of book.assets ?? []) {
    files.push([`OEBPS/${a.href}`, Buffer.isBuffer(a.data) ? a.data : Buffer.from(a.data), /\.(png|jpe?g)$/i.test(a.href)]);
  }
  for (const p of pages) files.push([`OEBPS/${p.href}`, Buffer.from(pageXhtml(p))]);
  return zip(files);
}

/** A relative address from one file in OEBPS to another, for stylesheets and links. */
export function relativeTo(fromHref, toHref) {
  const depth = fromHref.split("/").length - 1;
  return "../".repeat(0) + (depth === 0 ? toHref : "../".repeat(depth) + toHref);
}
