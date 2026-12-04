// Run with: node --test tests/prompts.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { chooseArgs, chooseChoices, chooseDefault, confirmArgs, promptArgs } from "../src/lib/scripts/prompts.ts";

test("a prompt takes its message, title and default, and falls back to the file name and OK", () => {
  assert.deepEqual(promptArgs("Address?", { default: "https://", title: "Scrape", okLabel: "Go" }, "scrape.ts"), {
    message: "Address?",
    title: "Scrape",
    value: "https://",
    okLabel: "Go",
  });
  assert.deepEqual(promptArgs("Address?", undefined, "scrape.ts"), {
    message: "Address?",
    title: "scrape.ts",
    value: "",
    okLabel: "OK",
  });
});

test("wrong types are ignored, and long text is capped", () => {
  const args = promptArgs(42, { default: { no: true }, title: 7, okLabel: null }, "a.ts");
  assert.equal(args.message, "");
  assert.equal(args.value, "");
  assert.equal(args.title, "a.ts");
  assert.equal(args.okLabel, "OK");
  assert.equal(promptArgs("x".repeat(5000), undefined, "a.ts").message.length, 1000);
});

test("a confirm takes its message, title and OK label", () => {
  assert.deepEqual(confirmArgs("Really?", { title: "Delete", okLabel: "Yes" }, "a.ts"), {
    message: "Really?",
    title: "Delete",
    okLabel: "Yes",
  });
});

test("choices can be strings or value and label objects; blanks and repeats are dropped", () => {
  assert.deepEqual(
    chooseChoices(["Fiction", { value: "nf", label: "Non-fiction" }, "", "Fiction", { value: "", label: "x" }, 5]),
    [
      { value: "Fiction", label: "Fiction" },
      { value: "nf", label: "Non-fiction" },
    ],
  );
});

test("a choice list must not be empty or missing", () => {
  assert.throws(() => chooseChoices([]), /at least one choice/);
  assert.throws(() => chooseChoices("nope"), /list of choices/);
});

test("the default must be one of the choices, otherwise the first is selected", () => {
  const choices = chooseChoices(["a", "b"]);
  assert.equal(chooseDefault({ default: "b" }, choices), "b");
  assert.equal(chooseDefault({ default: "zzz" }, choices), "a");
  assert.equal(chooseDefault(undefined, choices), "a");
});

test("a choose dialog gets its choices and starting value", () => {
  const args = chooseArgs("Pick", [{ value: "x", label: "Ex" }, "y"], { default: "y" }, "a.ts");
  assert.equal(args.value, "y");
  assert.equal(args.title, "a.ts");
  assert.deepEqual(args.choices, [
    { value: "x", label: "Ex" },
    { value: "y", label: "y" },
  ]);
});
