import type { Metadata } from "next";
import { Header } from "@/components/Header.tsx";
import { Footer } from "@/components/Footer.tsx";
import { DownloadList } from "@/components/DownloadList.tsx";
import { ArticleEnhancer } from "@/components/ArticleEnhancer.tsx";
import { standalonePage } from "@/lib/docs.ts";
import { renderMarkdown } from "@/lib/markdown.ts";

export const metadata: Metadata = {
  title: "Download",
  description: "Download SpineWriter for Windows, macOS or Linux.",
};

export default async function DownloadPage() {
  const page = standalonePage("download");
  const { html } = await renderMarkdown(page.body);
  return (
    <>
      <Header />
      <main className="mx-auto max-w-3xl px-5 py-12">
        <h1 className="text-3xl font-bold tracking-tight sm:text-4xl">Download SpineWriter</h1>
        <p className="mt-3 mb-8 text-lg" style={{ color: "var(--text-muted)" }}>
          Choose the installer for your system. The list comes from the latest published release on GitHub.
        </p>
        <DownloadList />
        <div className="prose-docs mt-12" dangerouslySetInnerHTML={{ __html: html }} />
        <ArticleEnhancer />
      </main>
      <Footer />
    </>
  );
}
