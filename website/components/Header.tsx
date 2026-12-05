"use client";

import { useEffect, useState } from "react";
import { SITE } from "@/site.config.ts";
import { asset } from "@/lib/paths.ts";
import { SearchDialog } from "./SearchDialog.tsx";
import { ThemeToggle } from "./ThemeToggle.tsx";

const LINKS = [
  { label: "Docs", href: "/docs/getting-started/" },
  { label: "Scripting", href: "/docs/scripts/" },
  { label: "Download", href: "/download/" },
  { label: "Samples", href: "/samples/" },
];

/** The top bar: the name, the main links, search, the theme switch and GitHub. Sticks to the top. */
export function Header() {
  const [searching, setSearching] = useState(false);

  // Ctrl+K (or Cmd+K) and "/" open search from anywhere on the site.
  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      const target = event.target as HTMLElement | null;
      const typing = target?.matches("input, textarea, [contenteditable]");
      if ((event.key === "k" && (event.ctrlKey || event.metaKey)) || (event.key === "/" && !typing)) {
        event.preventDefault();
        setSearching(true);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <header className="sticky top-0 z-40 border-b backdrop-blur" style={{ borderColor: "var(--border)", background: "color-mix(in srgb, var(--bg) 85%, transparent)" }}>
      <div className="mx-auto flex max-w-6xl items-center gap-4 px-5 py-3">
        <a href={asset("/")} className="flex items-center gap-2 font-semibold no-underline" style={{ color: "var(--text)" }}>
          <img src={asset("/logo.svg")} alt="" width={26} height={26} />
          <span>{SITE.name}</span>
        </a>
        <nav className="ml-4 hidden items-center gap-5 text-sm md:flex" aria-label="Main">
          {LINKS.map((link) => (
            <a key={link.href} href={asset(link.href)} style={{ color: "var(--text-muted)" }}>
              {link.label}
            </a>
          ))}
        </nav>
        <div className="ml-auto flex items-center gap-2">
          <button type="button" className="button" onClick={() => setSearching(true)} aria-label="Search the docs">
            <span aria-hidden="true">⌕</span>
            <span className="hidden sm:inline">Search</span>
            <kbd className="hidden rounded border px-1 text-xs sm:inline" style={{ borderColor: "var(--border)" }}>Ctrl K</kbd>
          </button>
          <ThemeToggle />
          <a className="button" href={SITE.repo} target="_blank" rel="noreferrer">
            GitHub
          </a>
        </div>
      </div>
      {searching && <SearchDialog onClose={() => setSearching(false)} />}
    </header>
  );
}
