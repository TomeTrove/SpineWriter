// The search index: one entry for each page and one for each of its headings. Built at publish time,
// searched in the browser (see components/Search.tsx).

export interface SearchPage {
  slug: string;
  title: string;
  section: string;
  text: string;
  headings: { id: string; text: string }[];
}

export interface SearchEntry {
  /** The address to open, relative to the site (for example "/docs/scripts/#dry-run"). */
  url: string;
  title: string;
  /** The heading this entry is for, or "" for the page itself. */
  heading: string;
  section: string;
  text: string;
}

export function buildSearchIndex(pages: SearchPage[]): SearchEntry[] {
  const entries: SearchEntry[] = [];
  for (const page of pages) {
    entries.push({
      url: `/docs/${page.slug}/`,
      title: page.title,
      heading: "",
      section: page.section,
      text: page.text,
    });
    for (const heading of page.headings) {
      entries.push({
        url: `/docs/${page.slug}/#${heading.id}`,
        title: page.title,
        heading: heading.text,
        section: page.section,
        text: heading.text,
      });
    }
  }
  return entries;
}
