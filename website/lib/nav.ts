// The documentation's structure: sections in order, and the previous and next page of each.

export interface NavPage {
  slug: string;
  title: string;
  section: string;
  order: number;
}

export interface NavSection<T extends NavPage = NavPage> {
  section: string;
  pages: T[];
}

/** Pages grouped by section, in the order the sections first appear, and by `order` within each. */
export function sectionsOf<T extends NavPage>(pages: T[]): NavSection<T>[] {
  const sections: NavSection<T>[] = [];
  for (const page of [...pages].sort((a, b) => a.order - b.order)) {
    let group = sections.find((s) => s.section === page.section);
    if (!group) {
      group = { section: page.section, pages: [] };
      sections.push(group);
    }
    group.pages.push(page);
  }
  return sections;
}

/** The page before and after `slug` in reading order. Missing at either end. */
export function neighbours<T extends NavPage>(pages: T[], slug: string): { prev: T | null; next: T | null } {
  const ordered = sectionsOf(pages).flatMap((s) => s.pages);
  const at = ordered.findIndex((p) => p.slug === slug);
  if (at < 0) return { prev: null, next: null };
  return { prev: ordered[at - 1] ?? null, next: ordered[at + 1] ?? null };
}
