"use client";

import { useEffect, useState } from "react";
import type { Heading } from "@/lib/markdown.ts";

/** The "On this page" list. The heading being read is highlighted as the page scrolls. */
export function TableOfContents({ headings }: { headings: Heading[] }) {
  const [current, setCurrent] = useState<string | null>(headings[0]?.id ?? null);

  useEffect(() => {
    const elements = headings
      .map((h) => document.getElementById(h.id))
      .filter((el): el is HTMLElement => el !== null);
    if (elements.length === 0) return;
    const observer = new IntersectionObserver(
      (entries) => {
        // The heading nearest the top of the screen that has passed it is the one being read.
        const passed = entries.filter((e) => e.boundingClientRect.top < 120).sort((a, b) => b.boundingClientRect.top - a.boundingClientRect.top);
        if (passed.length > 0) setCurrent(passed[0].target.id);
      },
      { rootMargin: "-80px 0px -70% 0px" },
    );
    elements.forEach((el) => observer.observe(el));
    return () => observer.disconnect();
  }, [headings]);

  if (headings.length === 0) return null;

  return (
    <nav aria-label="On this page" className="text-sm">
      <p className="mb-2 text-xs font-semibold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>On this page</p>
      <ul className="flex flex-col gap-1 border-l" style={{ borderColor: "var(--border)" }}>
        {headings.map((h) => (
          <li key={h.id}>
            <a
              href={`#${h.id}`}
              className="-ml-px block border-l-2 py-0.5 no-underline"
              style={{
                paddingLeft: h.level === 3 ? "1.4rem" : "0.75rem",
                borderColor: current === h.id ? "var(--accent)" : "transparent",
                color: current === h.id ? "var(--text)" : "var(--text-muted)",
              }}
            >
              {h.text}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  );
}
