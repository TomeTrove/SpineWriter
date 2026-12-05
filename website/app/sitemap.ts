import type { MetadataRoute } from "next";
import { docPages } from "@/lib/docs.ts";
import { BASE_PATH } from "@/lib/paths.ts";
import { SITE } from "@/site.config.ts";

export const dynamic = "force-static";

export default function sitemap(): MetadataRoute.Sitemap {
  const root = `${SITE.origin}${BASE_PATH}`;
  return [
    { url: `${root}/`, changeFrequency: "monthly" },
    { url: `${root}/download/`, changeFrequency: "weekly" },
    ...docPages().map((page) => ({ url: `${root}/docs/${page.slug}/`, changeFrequency: "monthly" as const })),
  ];
}
