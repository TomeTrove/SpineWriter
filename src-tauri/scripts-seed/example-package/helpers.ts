// A module of the package. main.ts imports it; it has no defineScript and is never run on its own.

/** Turns a chapter title into a short, file-name-safe slug. */
export function slugify(title: string): string {
  return title
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 60) || "chapter";
}
