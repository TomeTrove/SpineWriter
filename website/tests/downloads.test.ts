import { test } from "node:test";
import assert from "node:assert/strict";
import { buildRows, platformOf, type Asset } from "../lib/downloads.ts";

const ASSETS: Asset[] = [
  { name: "SpineWriter_0.3.0_x64-setup.exe", browser_download_url: "https://x/setup.exe" },
  { name: "SpineWriter_0.3.0_x64_en-US.msi", browser_download_url: "https://x/a.msi" },
  { name: "SpineWriter_0.3.0_aarch64.dmg", browser_download_url: "https://x/arm.dmg" },
  { name: "SpineWriter_0.3.0_x64.dmg", browser_download_url: "https://x/intel.dmg" },
  { name: "SpineWriter_0.3.0_amd64.AppImage", browser_download_url: "https://x/app.AppImage" },
  { name: "latest.json", browser_download_url: "https://x/latest.json" },
];

test("each kind of installer in the release gets a row, and unknown files are left out", () => {
  const rows = buildRows(ASSETS);
  assert.deepEqual(
    rows.map((r) => r.label),
    ["Windows installer", "Windows MSI", "macOS (Apple silicon)", "macOS (Intel)", "Linux AppImage"],
  );
  assert.equal(rows[0].note, "Recommended");
  assert.equal(rows[0].files[0].url, "https://x/setup.exe");
});

test("a release with no installers gives no rows", () => {
  assert.deepEqual(buildRows([{ name: "notes.txt", browser_download_url: "u" }]), []);
});

test("the system is read from the browser's user agent", () => {
  assert.equal(platformOf("Mozilla/5.0 (Windows NT 10.0; Win64; x64)"), "windows");
  assert.equal(platformOf("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0)"), "mac");
  assert.equal(platformOf("Mozilla/5.0 (X11; Linux x86_64)"), "linux");
  assert.equal(platformOf("curl/8.0"), null);
});
