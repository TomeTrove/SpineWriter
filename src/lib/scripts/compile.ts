import { transform } from "sucrase";
import { LIBRARIES } from "./libs";

const blobUrls: string[] = [];

/**
 * Turns a TypeScript script into an ES module. Types are removed by sucrase, and each
 * import specifier is replaced with a blob: URL of a shim for an allowed library.
 * Any other import fails here, with a message that says what to use instead.
 */
export function compileScript(source: string, fileName: string): string {
  const { code } = transform(source, { transforms: ["typescript"], filePath: fileName });
  return code.replace(
    /(\bfrom\s+|\bimport\s*\(?\s*)(["'])([^"'\r\n]+)\2/g,
    (_match, prefix: string, quote: string, specifier: string) =>
      `${prefix}${quote}${shimUrl(specifier)}${quote}`,
  );
}

/** Imports a compiled script module and returns its namespace. */
export async function loadModule(code: string): Promise<{ default?: unknown }> {
  const url = URL.createObjectURL(new Blob([code], { type: "text/javascript" }));
  blobUrls.push(url);
  try {
    return await import(/* @vite-ignore */ url);
  } finally {
    releaseBlobUrls();
  }
}

function releaseBlobUrls(): void {
  for (const url of blobUrls.splice(0)) URL.revokeObjectURL(url);
  shims.clear();
}

const shims = new Map<string, string>();

function shimUrl(specifier: string): string {
  const cached = shims.get(specifier);
  if (cached) return cached;
  const lib = LIBRARIES[specifier];
  if (!lib) {
    const hint = specifier.startsWith(".")
      ? "Relative imports are not supported; put the code in the script itself."
      : `Scripts can import "epub-scripter", "cheerio" and "yaml". To write files, use ctx.exportFile(name, text).`;
    throw new Error(`Cannot import "${specifier}" in a script. ${hint}`);
  }
  const url = URL.createObjectURL(new Blob([shimSource(specifier, lib)], { type: "text/javascript" }));
  blobUrls.push(url);
  shims.set(specifier, url);
  return url;
}

function shimSource(specifier: string, lib: Record<string, unknown>): string {
  const lines = [
    `const __lib = globalThis.__spinewriterLibs[${JSON.stringify(specifier)}];`,
    "export default __lib.default ?? __lib;",
  ];
  for (const key of Object.keys(lib)) {
    if (key !== "default" && /^[A-Za-z_$][\w$]*$/.test(key)) {
      lines.push(`export const ${key} = __lib[${JSON.stringify(key)}];`);
    }
  }
  return lines.join("\n");
}
