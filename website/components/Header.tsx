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
  const [menuOpen, setMenuOpen] = useState(false);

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

  // The phone menu closes on Escape, and when the window grows to the desktop layout.
  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (event.key === "Escape") setMenuOpen(false);
    }
    const wide = window.matchMedia("(min-width: 768px)");
    function onWide() {
      if (wide.matches) setMenuOpen(false);
    }
    window.addEventListener("keydown", onKey);
    wide.addEventListener("change", onWide);
    return () => {
      window.removeEventListener("keydown", onKey);
      wide.removeEventListener("change", onWide);
    };
  }, []);

  return (
    <header className="sticky top-0 z-40 border-b backdrop-blur" style={{ borderColor: "var(--border)", background: "color-mix(in srgb, var(--bg) 85%, transparent)" }}>
      <div className="mx-auto flex max-w-6xl items-center gap-2 px-4 py-3 sm:gap-4 sm:px-5">
        <a href={asset("/")} className="flex min-w-0 items-center gap-2 font-semibold no-underline" style={{ color: "var(--text)" }}>
          <img src={asset("/logo.svg")} alt="" width={26} height={26} />
          <span className="truncate">{SITE.name}</span>
        </a>
        <nav className="ml-4 hidden items-center gap-5 text-sm md:flex" aria-label="Main">
          {LINKS.map((link) => (
            <a key={link.href} href={asset(link.href)} style={{ color: "var(--text-muted)" }}>
              {link.label}
            </a>
          ))}
          <a href={SITE.discord} target="_blank" rel="noreferrer" style={{ color: "var(--text-muted)" }}>
            Discord
          </a>
        </nav>
        <div className="ml-auto flex items-center gap-1.5 sm:gap-2">
          <button type="button" className="button compact" onClick={() => setSearching(true)} aria-label="Search the docs">
            <span aria-hidden="true">⌕</span>
            <span className="hidden sm:inline">Search</span>
            <kbd className="hidden rounded border px-1 text-xs md:inline" style={{ borderColor: "var(--border)" }}>Ctrl K</kbd>
          </button>
          <ThemeToggle />
          {/* The wrappers hide the buttons: the .button class sets its own display, which would win over "hidden". */}
          <div className="hidden md:block">
            <a className="button" href={SITE.repo} target="_blank" rel="noreferrer">
              GitHub
            </a>
          </div>
          <div className="md:hidden">
            <button
              type="button"
              className="button compact"
              aria-label={menuOpen ? "Close the menu" : "Open the menu"}
              aria-expanded={menuOpen}
              aria-controls="mobile-menu"
              onClick={() => setMenuOpen((open) => !open)}
            >
              <span aria-hidden="true">{menuOpen ? "✕" : "☰"}</span>
            </button>
          </div>
        </div>
      </div>
      {menuOpen && (
        <nav id="mobile-menu" aria-label="Main" className="border-t px-4 py-2 md:hidden" style={{ borderColor: "var(--border)", background: "var(--bg)" }}>
          <ul className="flex flex-col">
            {LINKS.map((link) => (
              <li key={link.href}>
                <a className="block py-3 text-base" href={asset(link.href)} onClick={() => setMenuOpen(false)} style={{ color: "var(--text)" }}>
                  {link.label}
                </a>
              </li>
            ))}
            <li>
              <a className="block py-3 text-base" href={SITE.discord} target="_blank" rel="noreferrer" style={{ color: "var(--text)" }}>
                Discord
              </a>
            </li>
            <li>
              <a className="block py-3 text-base" href={SITE.repo} target="_blank" rel="noreferrer" style={{ color: "var(--text)" }}>
                GitHub
              </a>
            </li>
          </ul>
        </nav>
      )}
      {searching && <SearchDialog onClose={() => setSearching(false)} />}
    </header>
  );
}
