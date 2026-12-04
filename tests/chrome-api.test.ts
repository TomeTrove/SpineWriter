// Run with: node --test tests/chrome-api.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { ChromeApi, type ChromeRequest } from "../src/lib/scripts/chrome.ts";

/** A fake app: records each request and answers the page methods the API uses. */
function fakeApp(evaluate: (expression: string) => unknown = () => true) {
  const calls: { method: string; args: unknown[] }[] = [];
  const request: ChromeRequest = async (method, args) => {
    calls.push({ method, args });
    if (method === "chromeNewPage") return "p1";
    if (method === "chromeSend") {
      const [, cdp, params] = args as [string, string, { expression?: string; url?: string }];
      if (cdp === "Runtime.evaluate") {
        return { result: { value: evaluate(params.expression ?? "") } };
      }
      if (cdp === "Page.navigate") return {};
    }
    return undefined;
  };
  return { calls, request };
}

test("a selector is passed as a JavaScript string, so quotes cannot break out of it", async () => {
  const app = fakeApp();
  const page = await (await new ChromeApi(app.request).launch()).newPage("https://example.com");
  await page.click('a[href="x"]');
  const expression = (app.calls.at(-1)!.args[2] as { expression: string }).expression;
  assert.ok(expression.includes(JSON.stringify('a[href="x"]')));
  assert.ok(!expression.includes(`querySelector('a[href="x"]')`));
});

test("clicking something that is not there is an error", async () => {
  const app = fakeApp(() => false);
  const page = await (await new ChromeApi(app.request).launch()).newPage();
  await assert.rejects(page.click("#missing"), /No element matches "#missing"/);
});

test("a page script that throws is reported as an error", async () => {
  const request: ChromeRequest = async (method, args) => {
    if (method === "chromeNewPage") return "p1";
    if (method === "chromeSend") {
      return { exceptionDetails: { exception: { description: "ReferenceError: nope" } } };
    }
    return undefined;
  };
  const page = await (await new ChromeApi(request).launch()).newPage();
  await assert.rejects(page.evaluate("nope()"), /The page script failed: ReferenceError: nope/);
});

test("waitFor gives up after its timeout", async () => {
  const app = fakeApp(() => false);
  const page = await (await new ChromeApi(app.request).launch()).newPage();
  await assert.rejects(page.waitFor(".never", { timeout: 300 }), /Timed out waiting for "\.never" to appear/);
});

test("goto asks the app to navigate, then waits for the new address to load", async () => {
  const app = fakeApp((expression) => {
    if (expression === "location.href") return "about:blank";
    if (expression.includes("readyState")) return { href: "https://example.com/book", ready: "complete" };
    return undefined;
  });
  const page = await (await new ChromeApi(app.request).launch()).newPage();
  await page.goto("https://example.com/book");
  const navigate = app.calls.find((c) => c.method === "chromeSend" && (c.args[1] as string) === "Page.navigate");
  assert.deepEqual(navigate?.args[2], { url: "https://example.com/book" });
});

test("goto does not count the old blank page as loaded", async () => {
  const app = fakeApp((expression) => {
    if (expression === "location.href") return "about:blank";
    if (expression.includes("readyState")) return { href: "about:blank", ready: "complete" };
    return undefined;
  });
  const page = await (await new ChromeApi(app.request).launch()).newPage();
  await assert.rejects(page.goto("https://example.com/book", { timeout: 300 }), /Timed out waiting for/);
});

test("launch and connect send the matching requests, and close stops the browser", async () => {
  const app = fakeApp();
  const api = new ChromeApi(app.request);
  const browser = await api.launch({ headless: true });
  await browser.close();
  await api.connect(9222);
  assert.deepEqual(
    app.calls.map((c) => c.method),
    ["chromeLaunch", "chromeClose", "chromeConnect"],
  );
  assert.deepEqual(app.calls[0].args, [true]);
  assert.deepEqual(app.calls[2].args, [9222]);
});
