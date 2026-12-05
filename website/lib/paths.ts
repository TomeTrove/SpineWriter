// Where the site lives. GitHub Pages serves a project site under /<repo>/, so every root-relative
// address (images, links, the favicon) needs that prefix. It is set at build time, never hard-coded.

/** "" for a root site, "/SpineWriter" for a project site on GitHub Pages. */
export function normalizeBase(value: string): string {
  const trimmed = value.trim().replace(/\/+$/, "");
  if (trimmed === "") return "";
  return trimmed.startsWith("/") ? trimmed : `/${trimmed}`;
}

export const BASE_PATH = normalizeBase(process.env.NEXT_PUBLIC_BASE_PATH ?? "");

/**
 * Adds the base path to a root-relative address ("/docs/x/" becomes "/SpineWriter/docs/x/"). Other
 * addresses, and addresses that already have the base path, are returned unchanged.
 */
export function withBase(href: string, base: string = BASE_PATH): string {
  if (base === "" || !href.startsWith("/") || href.startsWith("//")) return href;
  if (href === base || href.startsWith(`${base}/`)) return href;
  return `${base}${href}`;
}

/** The address of a file or page on this site, with the base path. */
export function asset(path: string): string {
  return withBase(path);
}
