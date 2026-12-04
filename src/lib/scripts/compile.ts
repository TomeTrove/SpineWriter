import { transform } from "sucrase";
import { LIBRARIES } from "./libs";
import { importOrder, isLocalSpecifier, resolveImport, stripComments } from "./modules";

const blobUrls: string[] = [];

// Each import specifier in compiled code: `from "x"`, `import "x"` and `import("x")`.
const IMPORT_PATTERN = /(\bfrom\s+|\bimport\s*\(?\s*)(["'])([^"'\r\n]+)\2/g;

/**
 * Loads a script and the local modules it imports (see modules.ts). Each file's types are removed
 * by sucrase, and each import is replaced with the blob: URL of the module it names: a local module
 * already built (dependencies come first), or a shim for an allowed library. Any other import fails
 * here, with a message that says what to use instead.
 */
export async function loadProgram(
  entry: string,
  modules: Record<string, string>,
): Promise<{ default?: unknown }> {
  const urls = new Map<string, string>();
  try {
    for (const path of importOrder(entry, modules)) {
      // Comments go first, so an import written in a comment is neither loaded nor rewritten.
      const { code } = transform(stripComments(modules[path]), { transforms: ["typescript"], filePath: path });
      const linked = code.replace(IMPORT_PATTERN, (_match, prefix: string, quote: string, specifier: string) => {
        const target = isLocalSpecifier(specifier)
          ? urls.get(resolveImport(path, specifier))
          : shimUrl(specifier);
        if (target === undefined) throw new Error(`Cannot import "${specifier}" in ${path}.`);
        return `${prefix}${quote}${target}${quote}`;
      });
      const url = URL.createObjectURL(new Blob([linked], { type: "text/javascript" }));
      blobUrls.push(url);
      urls.set(path, url);
    }
    return await import(/* @vite-ignore */ urls.get(entry) ?? "");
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
    throw new Error(
      `Cannot import "${specifier}" in a script. Scripts can import "epub-scripter", "cheerio" and "yaml", and files in the scripts folder with "./", "../" or "@/". To write files, use ctx.exportFile(name, text).`,
    );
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
