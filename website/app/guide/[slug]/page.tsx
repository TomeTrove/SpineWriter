import { Redirect } from "@/components/Redirect.tsx";
import { docPages } from "@/lib/docs.ts";

// The guide used to live at /guide/<page>. These addresses still work, and move to /docs/<page>.
export const dynamicParams = false;

export function generateStaticParams() {
  return docPages().map((page) => ({ slug: page.slug }));
}

export default async function OldGuide({ params }: { params: Promise<{ slug: string }> }) {
  const { slug } = await params;
  const page = docPages().find((p) => p.slug === slug);
  return <Redirect to={`/docs/${slug}/`} label={page?.title ?? "the documentation"} />;
}
