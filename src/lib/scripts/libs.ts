import * as cheerio from "cheerio/slim";
import * as yaml from "yaml";
import { defineScript } from "./script";

/**
 * Modules a script may import. Each specifier maps to the module object the worker
 * already has; compile.ts wraps each one in a small module that re-exports its members.
 */
export const LIBRARIES: Record<string, Record<string, unknown>> = {
  "epub-scripter": { defineScript },
  spinewriter: { defineScript },
  cheerio: { ...cheerio },
  yaml: { ...yaml },
};

// Shim modules are created from blob: URLs, which cannot see the worker's bindings.
// They read the libraries from this global instead.
Object.defineProperty(globalThis, "__spinewriterLibs", { value: LIBRARIES });
