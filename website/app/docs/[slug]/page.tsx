import type { Metadata } from "next";
import { Header } from "@/components/Header.tsx";
import { Footer } from "@/components/Footer.tsx";
import { DocsNav } from "@/components/DocsNav.tsx";
import { TableOfContents } from "@/components/TableOfContents.tsx";
import { ArticleEnhancer } from "@/components/ArticleEnhancer.tsx";
import { docPages, renderDocPage } from "@/lib/docs.ts";
import { neighbours, sectionsOf } from "@/lib/nav.ts";
import { asset } from "@/lib/paths.ts";
import { SITE } from "@/site.config.ts";

// Only the pages that exist are built; anything else is a 404.
export const dynamicParams = false;

export function generateStaticParams() {
  return docPages().map((page) => ({ slug: page.slug }));
}

export async function generateMetadata({ params }: { params: Promise<{ slug: string }> }): Promise<Metadata> {
  const { slug } = await params;
  const page = await renderDocPage(slug);
  return { title: page.title, description: page.description };
}

export default async function DocPage({ params }: { params: Promise<{ slug: string }> }) {
  const { slug } = await params;
  const page = await renderDocPage(slug);
  const pages = docPages();
  const { prev, next } = neighbours(pages, slug);
  const sections = sectionsOf(pages);
  const editUrl = `${SITE.repo}/edit/main/website/content/docs/${slug}.md`;

  return (
    <>
      <Header />
      <div className="mx-auto grid max-w-6xl gap-10 px-5 py-10 md:grid-cols-[14rem_minmax(0,1fr)] xl:grid-cols-[14rem_minmax(0,1fr)_13rem]">
        <aside className="hidden md:block">
          <div className="sticky top-24">
            <DocsNav sections={sections} current={slug} />
          </div>
        </aside>

        <article className="min-w-0">
          <details className="mb-6 rounded-lg border p-3 md:hidden" style={{ borderColor: "var(--border)" }}>
            <summary className="cursor-pointer font-semibold">All pages</summary>
            <div className="mt-4">
              <DocsNav sections={sections} current={slug} />
            </div>
          </details>

          <p className="text-xs font-semibold uppercase tracking-wider" style={{ color: "var(--teal)" }}>
            {page.section}
          </p>
          <h1 className="mt-2 text-3xl font-bold tracking-tight sm:text-4xl">{page.title}</h1>
          {page.description && (
            <p className="mt-3 text-lg" style={{ color: "var(--text-muted)" }}>
              {page.description}
            </p>
          )}

          <div className="prose-docs mt-8" dangerouslySetInnerHTML={{ __html: page.html }} />
          <ArticleEnhancer />

          <nav className="mt-16 grid gap-4 border-t pt-8 sm:grid-cols-2" style={{ borderColor: "var(--border)" }} aria-label="Previous and next pages">
            {prev ? (
              <a href={asset(`/docs/${prev.slug}/`)} className="rounded-lg border p-4 no-underline" style={{ borderColor: "var(--border)" }}>
                <span className="block text-xs" style={{ color: "var(--text-muted)" }}>← Previous</span>
                <span className="font-semibold">{prev.title}</span>
              </a>
            ) : (
              <span />
            )}
            {next && (
              <a href={asset(`/docs/${next.slug}/`)} className="rounded-lg border p-4 text-right no-underline" style={{ borderColor: "var(--border)" }}>
                <span className="block text-xs" style={{ color: "var(--text-muted)" }}>Next →</span>
                <span className="font-semibold">{next.title}</span>
              </a>
            )}
          </nav>

          <p className="mt-8 text-sm">
            <a href={editUrl} target="_blank" rel="noreferrer">Edit this page on GitHub</a>
          </p>
        </article>

        <aside className="hidden xl:block">
          <div className="sticky top-24">
            <TableOfContents headings={page.headings} />
          </div>
        </aside>
      </div>
      <Footer />
    </>
  );
}
