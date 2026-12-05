import { docPages, renderDocPage } from "@/lib/docs.ts";
import { buildSearchIndex } from "@/lib/search.ts";

// Built once, with the site. The search runs in the browser, so it works offline.
export const dynamic = "force-static";

export async function GET() {
  const pages = await Promise.all(docPages().map((page) => renderDocPage(page.slug)));
  const index = buildSearchIndex(
    pages.map((page) => ({
      slug: page.slug,
      title: page.title,
      section: page.section,
      text: page.text,
      headings: page.headings.map((h) => ({ id: h.id, text: h.text })),
    })),
  );
  return Response.json(index);
}
