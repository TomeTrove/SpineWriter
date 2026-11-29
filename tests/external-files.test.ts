// Run with: node --test tests/external-files.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { externalName, externalPath, folderChoices, folderOptions, isExternalName, tabLabels } from "../src/lib/files/external.ts";

test("the folder choices list every folder in the book, with the ones above them", () => {
  const folders = folderChoices(["OEBPS/text/ch1.xhtml", "OEBPS/style.css", "mimetype"], ["Notes/empty"]);
  assert.deepEqual(folders, ["Notes", "Notes/empty", "OEBPS", "OEBPS/text"]);
});

test("the folder choices start with the top level", () => {
  assert.deepEqual(folderOptions(["OEBPS"]), [
    { value: "", label: "Top level" },
    { value: "OEBPS", label: "OEBPS" },
  ]);
});

test("an external tab name is the path behind a prefix, and round-trips", () => {
  const name = externalName("C:\\Users\\me\\settings.json");
  assert.equal(isExternalName(name), true);
  assert.equal(externalPath(name), "C:\\Users\\me\\settings.json");
});

test("a book entry is never mistaken for an external file", () => {
  assert.equal(isExternalName("OEBPS/text/ch1.xhtml"), false);
});

test("tabs show the file name, and add the folder when two share one", () => {
  const labels = tabLabels([
    externalName("C:\\one\\notes.txt"),
    externalName("C:\\two\\notes.txt"),
    "OEBPS/text/ch1.xhtml",
  ]);
  assert.equal(labels.get(externalName("C:\\one\\notes.txt")), "notes.txt (one)");
  assert.equal(labels.get(externalName("C:\\two\\notes.txt")), "notes.txt (two)");
  assert.equal(labels.get("OEBPS/text/ch1.xhtml"), "ch1.xhtml");
});

test("a file alone keeps its plain name", () => {
  assert.equal(tabLabels([externalName("/home/me/style.css")]).get(externalName("/home/me/style.css")), "style.css");
});
