import type { MetadataRoute } from "next";
import { BASE_PATH } from "@/lib/paths.ts";
import { SITE } from "@/site.config.ts";

export const dynamic = "force-static";

export default function robots(): MetadataRoute.Robots {
  return {
    rules: { userAgent: "*", allow: "/" },
    sitemap: `${SITE.origin}${BASE_PATH}/sitemap.xml`,
  };
}
