import type { NextConfig } from "next";
import path from "node:path";

// A static export: `next build` writes plain files to out/, which GitHub Pages serves.
// NEXT_PUBLIC_BASE_PATH is "/<repo>" for a project site and empty for a root site.
const config: NextConfig = {
  output: "export",
  basePath: process.env.NEXT_PUBLIC_BASE_PATH ?? "",
  trailingSlash: true,
  images: { unoptimized: true },
  reactStrictMode: true,
  // This folder is a workspace of its own, though the repository has another lockfile above it.
  turbopack: { root: path.resolve(import.meta.dirname) },
};

export default config;
