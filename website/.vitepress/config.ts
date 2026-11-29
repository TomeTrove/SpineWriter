// Served from https://keeganbruer.github.io/SpineWriter/
// A type-only import is used: a runtime import of "vitepress" here breaks the page build.
import type { UserConfig } from "vitepress";

const config: UserConfig = {
  title: "SpineWriter",
  description:
    "A fast EPUB editor: code-level editing, a Reader with audio and read-aloud, file management, Find & Replace and TypeScript scripts.",
  base: "/SpineWriter/",
  appearance: "dark",
  head: [
    ["link", { rel: "icon", type: "image/svg+xml", href: "/SpineWriter/favicon.svg" }],
    // Link previews (Slack, Discord, X, etc.) use these. Their image URLs must be absolute.
    ["meta", { property: "og:type", content: "website" }],
    ["meta", { property: "og:site_name", content: "SpineWriter" }],
    ["meta", { property: "og:title", content: "SpineWriter: a fast EPUB editor" }],
    ["meta", { property: "og:description", content: "Edit EPUB code, read and listen, manage files, find and replace, and script books in TypeScript." }],
    ["meta", { property: "og:url", content: "https://tometrove.github.io/SpineWriter/" }],
    ["meta", { property: "og:image", content: "https://tometrove.github.io/SpineWriter/social-preview.png" }],
    ["meta", { property: "og:image:width", content: "1280" }],
    ["meta", { property: "og:image:height", content: "640" }],
    ["meta", { name: "twitter:card", content: "summary_large_image" }],
    ["meta", { name: "twitter:image", content: "https://tometrove.github.io/SpineWriter/social-preview.png" }],
    ["meta", { name: "theme-color", content: "#1e1e1e" }],
  ],
  lang: "en-US",
  themeConfig: {
    logo: "/logo.svg",
    nav: [
      { text: "Guide", link: "/guide/getting-started" },
      { text: "Scripting", link: "/guide/scripts" },
      { text: "Download", link: "/download" },
      { text: "GitHub", link: "https://github.com/KeeganBruer/SpineWriter" },
    ],
    sidebar: {
      "/guide/": [
        {
          text: "User guide",
          items: [
            { text: "Getting started", link: "/guide/getting-started" },
            { text: "Reader and audio", link: "/guide/reader" },
            { text: "Metadata and cover", link: "/guide/metadata" },
            { text: "Files", link: "/guide/files" },
            { text: "Find & Replace", link: "/guide/find-replace" },
            { text: "Scripts", link: "/guide/scripts" },
          ],
        },
      ],
    },
    socialLinks: [{ icon: "github", link: "https://github.com/KeeganBruer/SpineWriter" }],
    search: { provider: "local" },
    editLink: {
      pattern: "https://github.com/KeeganBruer/SpineWriter/edit/main/website/:path",
      text: "Edit this page on GitHub",
    },
    footer: {
      message: "SpineWriter is open source.",
      copyright: "SpineWriter",
    },
  },
};

export default config;
