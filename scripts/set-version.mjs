#!/usr/bin/env node
// Sets the app version in every file that records it, so they can never disagree:
//   package.json, package-lock.json, src-tauri/tauri.conf.json, src-tauri/Cargo.toml, src-tauri/Cargo.lock
//
//   node scripts/set-version.mjs 0.4.0        set the version to 0.4.0
//   node scripts/set-version.mjs --from-tag   take it from the GITHUB_REF_NAME tag (e.g. v0.4.0)
//   node scripts/set-version.mjs --check      fail if the files disagree with each other
//
// The release workflow runs --from-tag before it builds, so a tag v0.4.0 always produces 0.4.0.
// Only the version values are replaced, so the rest of each file keeps its exact text.
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const SEMVER = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/;

const files = {
  packageJson: join(root, "package.json"),
  packageLock: join(root, "package-lock.json"),
  tauriConf: join(root, "src-tauri", "tauri.conf.json"),
  cargoToml: join(root, "src-tauri", "Cargo.toml"),
  cargoLock: join(root, "src-tauri", "Cargo.lock"),
};

// Each pattern captures the text before the version value, so only the value is replaced.
const PATTERNS = {
  // The first "version" key of package.json, tauri.conf.json and package-lock.json is the app version.
  jsonTop: /^(\s*"version":\s*)"[^"]+"/m,
  // package-lock.json also records it under packages[""].
  jsonLockPackages: /("packages":\s*\{\s*"":\s*\{[\s\S]*?"version":\s*)"[^"]+"/,
  cargoToml: /^(version = )"[^"]+"/m,
  cargoLock: /(name = "spinewriter"\r?\nversion = )"[^"]+"/,
};

const readJson = (path) => JSON.parse(readFileSync(path, "utf8"));

/** The version each file currently records. */
function current() {
  return {
    "package.json": readJson(files.packageJson).version,
    "package-lock.json": readJson(files.packageLock).version,
    'package-lock.json (packages[""])': readJson(files.packageLock).packages?.[""]?.version,
    "tauri.conf.json": readJson(files.tauriConf).version,
    "Cargo.toml": readFileSync(files.cargoToml, "utf8").match(/^version = "([^"]+)"/m)?.[1],
    "Cargo.lock": readFileSync(files.cargoLock, "utf8").match(/name = "spinewriter"\r?\nversion = "([^"]+)"/)?.[1],
  };
}

/** Replaces the value matched by `pattern` (the first match) in `path`. */
function replaceValue(path, pattern, version) {
  const text = readFileSync(path, "utf8");
  if (!pattern.test(text)) throw new Error(`No version found in ${path}`);
  writeFileSync(path, text.replace(pattern, (_match, before) => `${before}"${version}"`));
}

function set(version) {
  replaceValue(files.packageJson, PATTERNS.jsonTop, version);
  replaceValue(files.packageLock, PATTERNS.jsonTop, version);
  replaceValue(files.packageLock, PATTERNS.jsonLockPackages, version);
  replaceValue(files.tauriConf, PATTERNS.jsonTop, version);
  replaceValue(files.cargoToml, PATTERNS.cargoToml, version);
  replaceValue(files.cargoLock, PATTERNS.cargoLock, version);
}

const arg = process.argv[2];
if (arg === "--check") {
  const versions = current();
  const distinct = [...new Set(Object.values(versions))];
  if (distinct.length !== 1 || distinct[0] === undefined) {
    const listing = Object.entries(versions)
      .map(([file, v]) => `  ${file}: ${v}`)
      .join("\n");
    console.error(`The version files disagree:\n${listing}`);
    process.exit(1);
  }
  console.log(`All version files say ${distinct[0]}.`);
} else {
  let version = arg;
  if (arg === "--from-tag") {
    const tag = process.env.GITHUB_REF_NAME ?? "";
    if (!/^v\d/.test(tag)) {
      console.log(`No version tag (GITHUB_REF_NAME is "${tag}"); the version files are left as they are.`);
      process.exit(0);
    }
    version = tag.slice(1);
  }
  if (!version || !SEMVER.test(version)) {
    console.error("Usage: node scripts/set-version.mjs <x.y.z> | --from-tag | --check");
    process.exit(1);
  }
  set(version);
  console.log(`Set the version to ${version} in package.json, package-lock.json, tauri.conf.json, Cargo.toml and Cargo.lock.`);
}
