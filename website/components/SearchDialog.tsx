"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import MiniSearch from "minisearch";
import { asset } from "@/lib/paths.ts";
import type { SearchEntry } from "@/lib/search.ts";

type Indexed = SearchEntry & { id: number };

/** Search over the documentation: a palette that opens with Ctrl+K. The index is loaded once, on first open. */
export function SearchDialog({ onClose }: { onClose: () => void }) {
  const [entries, setEntries] = useState<Indexed[] | null>(null);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const [failed, setFailed] = useState(false);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    input.current?.focus();
    fetch(asset("/search-index.json"))
      .then((response) => {
        if (!response.ok) throw new Error(String(response.status));
        return response.json() as Promise<SearchEntry[]>;
      })
      .then((list) => setEntries(list.map((entry, id) => ({ ...entry, id }))))
      .catch(() => setFailed(true));
  }, []);

  const index = useMemo(() => {
    if (!entries) return null;
    const search = new MiniSearch<Indexed>({
      fields: ["title", "heading", "text"],
      storeFields: ["title", "heading", "section", "url"],
      searchOptions: { prefix: true, fuzzy: 0.15, boost: { heading: 3, title: 2 } },
    });
    search.addAll(entries);
    return search;
  }, [entries]);

  const hits = useMemo(() => {
    if (!index || query.trim() === "") return [];
    return index.search(query).slice(0, 12) as unknown as (Indexed & { score: number })[];
  }, [index, query]);

  useEffect(() => setActive(0), [query]);

  function go(url: string) {
    window.location.href = asset(url);
  }

  function onKey(event: React.KeyboardEvent) {
    if (event.key === "Escape") onClose();
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setActive((a) => Math.min(a + 1, hits.length - 1));
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      setActive((a) => Math.max(a - 1, 0));
    }
    if (event.key === "Enter" && hits[active]) go(hits[active].url);
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/50 px-3 pt-16 sm:px-4 sm:pt-24"
      onClick={(e) => e.target === e.currentTarget && onClose()}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Search the documentation"
        className="w-full max-w-xl rounded-lg border p-3 shadow-2xl"
        style={{ background: "var(--bg-card)", borderColor: "var(--border)", color: "var(--text)" }}
      >
        <input
          ref={input}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKey}
          placeholder="Search the documentation"
          aria-label="Search the documentation"
          aria-controls="search-results"
          className="w-full rounded-md border px-3 py-2 text-base outline-none"
          style={{ background: "var(--bg)", borderColor: "var(--border)", color: "var(--text)" }}
        />
        <ul id="search-results" role="listbox" className="mt-2 max-h-[60vh] overflow-auto">
          {failed && <li className="px-2 py-3 text-sm" style={{ color: "var(--text-muted)" }}>The search index could not be loaded.</li>}
          {!failed && !entries && <li className="px-2 py-3 text-sm" style={{ color: "var(--text-muted)" }}>Loading…</li>}
          {entries && query.trim() !== "" && hits.length === 0 && (
            <li className="px-2 py-3 text-sm" style={{ color: "var(--text-muted)" }}>No matches for “{query}”.</li>
          )}
          {hits.map((hit, i) => (
            <li key={hit.url} role="option" aria-selected={i === active}>
              <a
                href={asset(hit.url)}
                onMouseEnter={() => setActive(i)}
                className="block rounded-md px-3 py-2 no-underline"
                style={{ background: i === active ? "var(--glow)" : "transparent", color: "var(--text)" }}
              >
                <span className="block text-sm font-semibold">{hit.heading || hit.title}</span>
                <span className="block text-xs" style={{ color: "var(--text-muted)" }}>
                  {hit.heading ? `${hit.title} · ` : ""}
                  {hit.section}
                </span>
              </a>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
