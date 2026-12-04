// Run with: node --test tests/modules.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { entryFor, importOrder, isLocalSpecifier, loadGraph, localImports, resolveImport, stripComments } from "../src/lib/scripts/modules.ts";

test("relative imports are resolved from the importing file's folder", () => {
  assert.equal(resolveImport("pkg/main.ts", "./helpers"), "pkg/helpers.ts");
  assert.equal(resolveImport("pkg/sub/a.ts", "../names.ts"), "pkg/names.ts");
  assert.equal(resolveImport("one.ts", "./lib/x"), "lib/x.ts");
});

test("@/ imports are always from the scripts folder, wherever the importing file is", () => {
  assert.equal(resolveImport("pkg/sub/a.ts", "@/shared/dom"), "shared/dom.ts");
  assert.equal(resolveImport("main.ts", "@/shared/dom"), "shared/dom.ts");
});

test("an import cannot leave the scripts folder", () => {
  assert.throws(() => resolveImport("main.ts", "../outside"), /outside the scripts folder/);
  assert.throws(() => resolveImport("pkg/main.ts", "../../outside"), /outside the scripts folder/);
  assert.throws(() => resolveImport("pkg/main.ts", "@/../outside"), /outside the scripts folder/);
});

test("only ./, ../ and @/ are local; packages and libraries are not", () => {
  assert.equal(isLocalSpecifier("./x"), true);
  assert.equal(isLocalSpecifier("../x"), true);
  assert.equal(isLocalSpecifier("@/x"), true);
  assert.equal(isLocalSpecifier("@scope/pkg"), false);
  assert.equal(isLocalSpecifier("cheerio"), false);
  assert.equal(isLocalSpecifier("spinewriter"), false);
});

test("the local imports of a script are found, and library imports are left out", () => {
  const source = `import { defineScript } from "spinewriter";
import { x } from "./helpers";
export * from "@/shared/y";
const z = await import("../z");
import cheerio from "cheerio";`;
  assert.deepEqual(localImports(source), ["./helpers", "@/shared/y", "../z"]);
});

test("a regular expression with a quote or // in it does not hide the code after it", () => {
  const source = `const esc = (t) => t.replace(/"/g, "&quot;").replace(/&/g, "&amp;");
const url = "https://example.com";
import { x } from "./helpers";`;
  assert.deepEqual(localImports(source), ["./helpers"]);
  assert.ok(stripComments(source).includes(`"https://example.com"`));
  // A division is not a regular expression, so a later // is still a comment.
  assert.equal(stripComments("const r = a / b; // note"), "const r = a / b; ");
});

test("an import written in a comment is not followed", () => {
  const source = `// import { x } from "@/shared/y";
/* import { z } from "./gone"; */
import { a } from "./helpers";`;
  assert.deepEqual(localImports(source), ["./helpers"]);
  assert.equal(stripComments("a(); // note\nb(); /* x */ c();"), "a(); \nb();   c();");
});

test("loadGraph reads the entry and everything it imports, through nested folders", async () => {
  const files: Record<string, string> = {
    "pkg/main.ts": `import { a } from "./helpers"; import { b } from "@/shared/b";`,
    "pkg/helpers.ts": `import { c } from "./lib/c";`,
    "pkg/lib/c.ts": `export const c = 1;`,
    "shared/b.ts": `export const b = 2;`,
  };
  const read = async (path: string) => {
    if (!(path in files)) throw new Error(`no file ${path}`);
    return files[path];
  };
  const graph = await loadGraph("pkg/main.ts", read);
  assert.equal(graph.entry, "pkg/main.ts");
  assert.deepEqual(Object.keys(graph.modules).sort(), ["pkg/helpers.ts", "pkg/lib/c.ts", "pkg/main.ts", "shared/b.ts"]);
});

test("a missing import is reported with the file that asked for it", async () => {
  const read = async (path: string) => {
    if (path === "pkg/main.ts") return `import { x } from "./gone";`;
    throw new Error("not found");
  };
  await assert.rejects(loadGraph("pkg/main.ts", read), /Cannot import "pkg\/gone.ts" from pkg\/main.ts/);
});

test("importOrder puts every module after the modules it imports", () => {
  const modules = {
    "pkg/main.ts": `import "./helpers";`,
    "pkg/helpers.ts": `import "./lib/c";`,
    "pkg/lib/c.ts": `export const c = 1;`,
  };
  assert.deepEqual(importOrder("pkg/main.ts", modules), ["pkg/lib/c.ts", "pkg/helpers.ts", "pkg/main.ts"]);
});

test("a circular import is an error that names the cycle", () => {
  const modules = {
    "pkg/main.ts": `import "./a";`,
    "pkg/a.ts": `import "./b";`,
    "pkg/b.ts": `import "./a";`,
  };
  assert.throws(() => importOrder("pkg/main.ts", modules), /Circular import: pkg\/a.ts imports pkg\/b.ts imports pkg\/a.ts/);
});

test("the file to run is the file itself at the top, the package's main.ts in a package, and nothing in a library", () => {
  const all = ["one.ts", "pkg/main.ts", "pkg/helpers.ts", "lib/names.ts"];
  assert.equal(entryFor("one.ts", all), "one.ts");
  assert.equal(entryFor("pkg/helpers.ts", all), "pkg/main.ts");
  assert.equal(entryFor("pkg/main.ts", all), "pkg/main.ts");
  assert.equal(entryFor("lib/names.ts", all), null);
});
