// Checks the built site in out/ (run `npm run build` first). Every root-relative link and picture must
// point at a page that exists and carry the base path, so the site works under /<repo>/ on GitHub Pages.
// Set NEXT_PUBLIC_BASE_PATH to the base the site was built with (empty for a root site).
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { normalizeBase } from "../lib/paths.ts";

const OUT = path.join(import.meta.dirname, "..", "out");
const BASE = normalizeBase(process.env.NEXT_PUBLIC_BASE_PATH ?? "");

const built = fs.existsSync(OUT);

function htmlFiles(dir: string): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) return entry.name === "_next" ? [] : htmlFiles(full);
    return entry.name.endsWith(".html") ? [full] : [];
  });
}

/** The root-relative addresses (href and src) in a page, without the ones that are not links to this site. */
function localAddresses(html: string): string[] {
  return [...html.matchAll(/\s(?:href|src)="(\/[^"]*)"/g)].map((m) => m[1]);
}

/** Whether a built file exists for an address (with the base path removed). */
function exists(address: string): boolean {
  const local = address.split("#")[0].split("?")[0];
  const rel = BASE && local.startsWith(BASE) ? local.slice(BASE.length) : local;
  const file = path.join(OUT, rel);
  if (rel === "" || rel === "/") return fs.existsSync(path.join(OUT, "index.html"));
  return fs.existsSync(file) || fs.existsSync(path.join(file, "index.html"));
}

test("every local address carries the base path", { skip: !built && "run npm run build first" }, () => {
  const bad: string[] = [];
  for (const file of htmlFiles(OUT)) {
    for (const address of localAddresses(fs.readFileSync(file, "utf8"))) {
      if (address.startsWith("/_next/")) continue;
      if (BASE && !(address === BASE || address.startsWith(`${BASE}/`))) bad.push(`${path.relative(OUT, file)}: ${address}`);
      if (!BASE && address.startsWith("/SpineWriter/")) bad.push(`${path.relative(OUT, file)}: ${address}`);
    }
  }
  assert.deepEqual(bad, []);
});

test("every local link and picture points at a page or file that was built", { skip: !built && "run npm run build first" }, () => {
  const missing: string[] = [];
  for (const file of htmlFiles(OUT)) {
    for (const address of localAddresses(fs.readFileSync(file, "utf8"))) {
      if (address.startsWith("/_next/")) continue;
      if (!exists(address)) missing.push(`${path.relative(OUT, file)}: ${address}`);
    }
  }
  assert.deepEqual(missing, []);
});

test("the pages the site promises are all built", { skip: !built && "run npm run build first" }, () => {
  for (const file of ["index.html", "download/index.html", "docs/getting-started/index.html", "docs/scripts/index.html", "guide/scripts/index.html", "search-index.json", "sitemap.xml", "robots.txt", "404.html"]) {
    assert.ok(fs.existsSync(path.join(OUT, file)), `${file} is missing`);
  }
});
