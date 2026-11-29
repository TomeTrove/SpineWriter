// Names of tabs for text files outside the open book. An external file's tab is named by its
// full path behind a prefix, so it can never match the name of a file inside the book. No app
// imports, so Node can test this file.

export const EXTERNAL_PREFIX = "ext:";

/** The tab name for a file outside the book. */
export function externalName(path: string): string {
  return EXTERNAL_PREFIX + path;
}

export function isExternalName(name: string): boolean {
  return name.startsWith(EXTERNAL_PREFIX);
}

/** The file's full path, for a tab name made by `externalName`. */
export function externalPath(name: string): string {
  return name.slice(EXTERNAL_PREFIX.length);
}

/** The last part of a path, on either kind of separator. */
function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** The name of the folder that holds a path, or "" when there is none. */
function folderName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts.length >= 2 ? (parts[parts.length - 2] ?? "") : "";
}

/**
 * Every folder in the book, as a path such as "OEBPS/text": the folders holding its files, the
 * folders above those, and the folders created empty. Sorted; "" (the top level) is not included.
 */
export function folderChoices(entryNames: readonly string[], emptyFolders: readonly string[]): string[] {
  const folders = new Set<string>();
  const addWithAncestors = (folder: string) => {
    const parts = folder.split("/").filter((p) => p !== "");
    for (let i = 1; i <= parts.length; i++) folders.add(parts.slice(0, i).join("/"));
  };
  for (const name of entryNames) addWithAncestors(name.split("/").slice(0, -1).join("/"));
  for (const folder of emptyFolders) addWithAncestors(folder);
  return [...folders].sort((a, b) => a.localeCompare(b));
}

/** The choices for the folder picker: the top level first, then each folder in the book. */
export function folderOptions(folders: readonly string[]): { value: string; label: string }[] {
  return [{ value: "", label: "Top level" }, ...folders.map((f) => ({ value: f, label: f }))];
}

/**
 * The label to show on each tab: the file name. When two tabs would show the same name, each
 * gets its folder name as well, so they can be told apart. Tabs for files in the book keep their
 * base name.
 */
export function tabLabels(names: readonly string[]): Map<string, string> {
  const base = (name: string) => (isExternalName(name) ? fileName(externalPath(name)) : fileName(name));
  const counts = new Map<string, number>();
  for (const name of names) counts.set(base(name), (counts.get(base(name)) ?? 0) + 1);
  const labels = new Map<string, string>();
  for (const name of names) {
    const b = base(name);
    const folder = isExternalName(name) ? folderName(externalPath(name)) : "";
    labels.set(name, (counts.get(b) ?? 0) > 1 && folder ? `${b} (${folder})` : b);
  }
  return labels;
}
