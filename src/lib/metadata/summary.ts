// Pure helpers for the read-only metadata page, so the wording and order are testable without Svelte.

export interface RoleLabel {
  code: string;
  label: string;
}

export interface PersonRole {
  name: string;
  role: string;
}

export interface PeopleGroup {
  label: string;
  names: string[];
}

export interface CollectionEntry {
  name: string;
  kind: string;
  position: string;
}

/**
 * The people of a book, grouped for the page: authors first, then each other role in the order the
 * settings list them, then any role the settings do not list (shown by its code, in order of appearance).
 */
export function contributorGroups(
  creators: string[],
  contributors: PersonRole[],
  roles: RoleLabel[],
): PeopleGroup[] {
  const groups: PeopleGroup[] = [];
  if (creators.length > 0) groups.push({ label: "Authors", names: [...creators] });

  const used = [...new Set(contributors.map((c) => c.role))];
  const known = roles.map((r) => r.code).filter((code) => used.includes(code));
  const unknown = used.filter((code) => !roles.some((r) => r.code === code));
  for (const code of [...known, ...unknown]) {
    const label = roles.find((r) => r.code === code)?.label ?? code;
    groups.push({ label, names: contributors.filter((c) => c.role === code).map((c) => c.name) });
  }
  return groups;
}

/** "The Lantern Saga, no. 2", or just the series name without a number. Empty when there is no series. */
export function seriesLine(series: string, index: string): string {
  const name = series.trim();
  if (name === "") return "";
  const number = index.trim();
  return number === "" ? name : `${name}, no. ${number}`;
}

/** "Night Shelf no. 1.5 (series)". The type is left out when there is none. */
export function collectionLine(collection: CollectionEntry): string {
  const number = collection.position.trim() === "" ? "" : ` no. ${collection.position.trim()}`;
  const kind = collection.kind.trim() === "" ? "" : ` (${collection.kind.trim()})`;
  return `${collection.name.trim()}${number}${kind}`;
}
