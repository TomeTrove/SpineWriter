// Run with: node --test tests/files-helpers.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { mediaTypeFor, manifestId, relativeHref, resolveHref, validatePath } from "../src/lib/files/paths.ts";
import { referencesTo, rewriteRefs } from "../src/lib/files/refs.ts";
import { addItem, manifestIdFor, manifestPaths, removeItem } from "../src/lib/files/opf.ts";

const OPF = "OEBPS/content.opf";

test("media types come from the extension", () => {
  assert.equal(mediaTypeFor("OEBPS/text/ch1.xhtml"), "application/xhtml+xml");
  assert.equal(mediaTypeFor("a/style.CSS"), "text/css");
  assert.equal(mediaTypeFor("img/cover.png"), "image/png");
  assert.equal(mediaTypeFor("noext"), "application/octet-stream");
});

test("validatePath rejects escapes and odd characters, and cleans slashes", () => {
  assert.deepEqual(validatePath("/OEBPS\\text/a.xhtml"), { ok: true, path: "OEBPS/text/a.xhtml" });
  assert.equal(validatePath("../evil.xhtml").ok, false);
  assert.equal(validatePath("a//b").ok, false);
  assert.equal(validatePath("a?.css").ok, false);
  assert.equal(validatePath("   ").ok, false);
});

test("relativeHref goes up, sideways and down, and encodes segments", () => {
  assert.equal(relativeHref("OEBPS/text", "OEBPS/style.css"), "../style.css");
  assert.equal(relativeHref("OEBPS/text", "OEBPS/text/ch 2.xhtml"), "ch%202.xhtml");
  assert.equal(relativeHref("OEBPS/text", "OEBPS/images/x.png"), "../images/x.png");
  assert.equal(relativeHref("", "OEBPS/a.css"), "OEBPS/a.css");
});

test("resolveHref decodes, drops fragments and resolves ..", () => {
  assert.equal(resolveHref("OEBPS/text", "../images/a%20b.png#x"), "OEBPS/images/a b.png");
  assert.equal(resolveHref("OEBPS/text", "ch1.xhtml?x=1#p"), "OEBPS/text/ch1.xhtml");
});

test("manifestId is unique and XML-safe", () => {
  const taken = new Set<string>(["ch-1"]);
  assert.equal(manifestId("text/ch 1.xhtml", taken), "ch-1-2");
  assert.equal(manifestId("1st.png", new Set()), "id-1st");
});

test("a moved chapter keeps links that still resolve, and re-points the ones that do not", () => {
  // ch1 moves text/ -> notes/. Its sibling ch2 moves with it, so "ch2.xhtml" still works.
  // The stylesheet and images did not move, so their links must now climb one folder less or more.
  const text = `<a href="ch2.xhtml#s1">next</a><link href="../style.css"/><img src="../images/a.png"/>`;
  const sameAfterMove = rewriteRefs(text, { oldPath: "OEBPS/text/ch1.xhtml", newPath: "OEBPS/notes/ch1.xhtml" }, (t) =>
    t === "OEBPS/text/ch2.xhtml" ? "OEBPS/notes/ch2.xhtml" : null,
  );
  assert.equal(sameAfterMove, text);

  // Only ch2 moves, to the book root: ch1's link to it must change, the stylesheet link must not.
  const onlySibling = rewriteRefs(text, { oldPath: "OEBPS/text/ch1.xhtml", newPath: "OEBPS/text/ch1.xhtml" }, (t) =>
    t === "OEBPS/text/ch2.xhtml" ? "OEBPS/ch2.xhtml" : null,
  );
  assert.equal(onlySibling, `<a href="../ch2.xhtml#s1">next</a><link href="../style.css"/><img src="../images/a.png"/>`);
});

test("a link to a renamed file is re-pointed, keeping its fragment", () => {
  const text = `<a href="text/ch 1.xhtml#intro">x</a>`;
  const out = rewriteRefs(text, { oldPath: "OEBPS/nav.xhtml", newPath: "OEBPS/nav.xhtml" }, (t) =>
    t === "OEBPS/text/ch 1.xhtml" ? "OEBPS/text/intro.xhtml" : null,
  );
  assert.equal(out, `<a href="text/intro.xhtml#intro">x</a>`);
});

test("CSS url() and @import are rewritten, quotes kept", () => {
  const css = `@import "../fonts/base.css";\nbody { background: url('../images/bg.png') }\np { background: url(../images/x.png) }`;
  const out = rewriteRefs(css, { oldPath: "OEBPS/css/a.css", newPath: "OEBPS/a.css" }, (t) =>
    t === "OEBPS/images/bg.png" ? "OEBPS/art/bg.png" : null,
  );
  // a.css moved from OEBPS/css/ up to OEBPS/, so every relative link is recomputed from there.
  assert.equal(
    out,
    `@import "fonts/base.css";\nbody { background: url('art/bg.png') }\np { background: url(images/x.png) }`,
  );
});

test("absolute, external, data and fragment-only references are left alone", () => {
  const text = `<a href="https://example.com/x">a</a><a href="#top">b</a><img src="data:image/png;base64,AAA"/><a href="/abs/x.xhtml">c</a>`;
  const out = rewriteRefs(text, { oldPath: "OEBPS/a.xhtml", newPath: "OEBPS/b/a.xhtml" }, () => "OEBPS/z.xhtml");
  assert.equal(out, text);
});

test("an untouched file with an unchanged folder keeps its text byte for byte", () => {
  const text = `<a   href='ch2.xhtml' >x</a>`;
  assert.equal(
    rewriteRefs(text, { oldPath: "OEBPS/text/a.xhtml", newPath: "OEBPS/text/a.xhtml" }, () => null),
    text,
  );
});

test("referencesTo lists the raw hrefs that point at a deleted file", () => {
  const text = `<a href="text/ch2.xhtml">1</a><a href="ch2.xhtml#x">2</a><a href="ch3.xhtml">3</a>`;
  assert.deepEqual(referencesTo(text, "OEBPS/nav.xhtml", "OEBPS/text/ch2.xhtml"), ["text/ch2.xhtml"]);
  assert.deepEqual(referencesTo(text, "OEBPS/text/ch1.xhtml", "OEBPS/text/ch2.xhtml"), ["ch2.xhtml#x"]);
});

const sampleOpf = `<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>
`;

test("addItem adds a manifest item and a spine entry, keeping the rest unchanged", () => {
  const out = addItem(sampleOpf, {
    id: "ch2",
    path: "OEBPS/text/ch2.xhtml",
    mediaType: "application/xhtml+xml",
    opfPath: OPF,
    spine: true,
  });
  assert.match(out, /<item id="ch2" href="text\/ch2\.xhtml" media-type="application\/xhtml\+xml"\/>/);
  assert.match(out, /<itemref idref="ch2"\/>\s*<\/spine>/);
  // Apart from the two added lines, the file is unchanged.
  const without = out
    .replace('\n    <item id="ch2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>', "")
    .replace('\n    <itemref idref="ch2"/>', "");
  assert.equal(without, sampleOpf);
});

test("removeItem drops the manifest item and its spine reference only", () => {
  const { opf, removed } = removeItem(sampleOpf, OPF, "OEBPS/text/ch1.xhtml");
  assert.equal(removed, true);
  assert.equal(
    opf,
    sampleOpf
      .replace('\n    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>', "")
      .replace('\n    <itemref idref="ch1"/>', ""),
  );
  assert.equal(manifestIdFor(opf, OPF, "OEBPS/text/ch1.xhtml"), undefined);
  assert.deepEqual(manifestPaths(opf, OPF), ["OEBPS/nav.xhtml"]);
});

test("removeItem reports when the file is not in the manifest", () => {
  assert.equal(removeItem(sampleOpf, OPF, "OEBPS/missing.xhtml").removed, false);
});
