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
