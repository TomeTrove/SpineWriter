// Local imports between a script and the modules it uses: "./x" and "../x" from the importing file's
// folder, and "@/x" from the scripts folder. No imports of its own, so Node can test this file.

/** An import that refers to a file in the scripts folder (not a library such as "cheerio"). */
export function isLocalSpecifier(specifier: string): boolean {
  return specifier.startsWith("./") || specifier.startsWith("../") || specifier.startsWith("@/");
}

/** Joins and cleans a path inside the scripts folder. Throws if it would climb above the folder. */
function normalizePath(path: string): string {
  const out: string[] = [];
  for (const part of path.split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") {
      if (out.length === 0) throw new Error(`"${path}" points outside the scripts folder.`);
      out.pop();
    } else {
      out.push(part);
    }
  }
  return out.join("/");
}

function dirOf(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i);
}

/**
 * The script-folder path an import names, from the importing file's path. "@/x" is from the
 * scripts folder; "./" and "../" are from the importing file's folder. The ".ts" is optional.
 */
export function resolveImport(fromPath: string, specifier: string): string {
  const fromRoot = specifier.startsWith("@/");
  const target = fromRoot ? specifier.slice(2) : specifier;
  const joined = fromRoot ? target : [dirOf(fromPath), target].filter((p) => p !== "").join("/");
  const resolved = normalizePath(joined);
  if (resolved === "") throw new Error(`"${specifier}" in ${fromPath} does not name a file.`);
  return resolved.endsWith(".ts") ? resolved : `${resolved}.ts`;
}

/**
 * Whether a `/` after the code so far starts a regular expression rather than a division. It does
 * after an operator, an opening bracket, a comma, or a keyword such as `return`.
 */
function startsRegex(before: string): boolean {
  const code = before.trimEnd();
  if (code === "") return true;
  if (/[(,=:[!&|?{};+\-*%<>~^]$/.test(code)) return true;
  return /\b(return|typeof|case|do|else|in|of|void|yield|await|throw)$/.test(code);
}

/**
 * The source with its // and /* *\/ comments removed (strings are kept as they are). Comments are
 * removed before imports are looked for, so an import written in a comment is not followed.
 */
export function stripComments(source: string): string {
  let out = "";
  let i = 0;
  while (i < source.length) {
    const c = source[i];
    const next = source[i + 1];
    if (c === '"' || c === "'" || c === "`") {
      let j = i + 1;
      while (j < source.length && source[j] !== c) {
        if (source[j] === "\\") j++;
        j++;
      }
      out += source.slice(i, j + 1);
      i = j + 1;
    } else if (c === "/" && next === "/") {
      const end = source.indexOf("\n", i);
      i = end < 0 ? source.length : end;
    } else if (c === "/" && next === "*") {
      const end = source.indexOf("*/", i + 2);
      i = end < 0 ? source.length : end + 2;
      out += " ";
    } else if (c === "/" && startsRegex(out)) {
      // A regular expression literal: copied as it is, so a quote or // inside it is not read as code.
      let j = i + 1;
      let inClass = false;
      while (j < source.length && source[j] !== "\n" && (source[j] !== "/" || inClass)) {
        if (source[j] === "\\") j++;
        else if (source[j] === "[") inClass = true;
        else if (source[j] === "]") inClass = false;
        j++;
      }
      out += source.slice(i, j + 1);
      i = j + 1;
    } else {
      out += c;
      i++;
    }
  }
  return out;
}

/** The local imports a script names, in the order they appear. Library imports are left out. */
export function localImports(source: string): string[] {
  const found: string[] = [];
  const pattern = /(?:\bfrom\s+|\bimport\s*\(?\s*)(["'])([^"'\r\n]+)\1/g;
  for (const match of stripComments(source).matchAll(pattern)) {
    if (isLocalSpecifier(match[2])) found.push(match[2]);
  }
  return found;
}

const message = (e: unknown): string => (e instanceof Error ? e.message : String(e));

/**
 * Reads a script and every local module it imports (and their imports), through `read`. Resolves
 * with the entry's path and the source of each file, keyed by path. A missing file is reported
 * with the file that imported it.
 */
export async function loadGraph(
  entry: string,
  read: (path: string) => Promise<string>,
): Promise<{ entry: string; modules: Record<string, string> }> {
  const modules: Record<string, string> = {};
  const visit = async (path: string, from: string | null): Promise<void> => {
    if (path in modules) return;
    let source: string;
    try {
      source = await read(path);
    } catch (e) {
      throw new Error(from ? `Cannot import "${path}" from ${from}: ${message(e)}` : message(e));
    }
    // Recorded before its imports are followed, so a cycle stops here (importOrder reports it).
    modules[path] = source;
    for (const specifier of localImports(source)) {
      await visit(resolveImport(path, specifier), path);
    }
  };
  await visit(entry, null);
  return { entry, modules };
}

/**
 * The order to build the modules in, so each one comes after the modules it imports. A circular
 * import is an error that names the cycle.
 */
export function importOrder(entry: string, modules: Record<string, string>): string[] {
  const order: string[] = [];
  const done = new Set<string>();
  const stack: string[] = [];
  const visit = (path: string): void => {
    if (done.has(path)) return;
    const at = stack.indexOf(path);
    if (at >= 0) {
      throw new Error(`Circular import: ${[...stack.slice(at), path].join(" imports ")}`);
    }
    const source = modules[path];
    if (source === undefined) throw new Error(`${path} is missing from the scripts folder.`);
    stack.push(path);
    for (const specifier of localImports(source)) visit(resolveImport(path, specifier));
    stack.pop();
    done.add(path);
    order.push(path);
  };
  visit(entry);
  return order;
}

/**
 * The file to run for a selected path. A file at the top of the scripts folder runs itself. A file
 * in a package (a folder with main.ts) runs that main.ts. A file in a folder without main.ts is a
 * module, and runs nothing: null.
 */
export function entryFor(path: string, allPaths: readonly string[]): string | null {
  const slash = path.indexOf("/");
  if (slash < 0) return path;
  const main = `${path.slice(0, slash)}/main.ts`;
  return allPaths.includes(main) ? main : null;
}
