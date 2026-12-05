import type { NavSection } from "@/lib/nav.ts";
import { asset } from "@/lib/paths.ts";

/** The documentation's sections and pages. The current page is marked. */
export function DocsNav({ sections, current }: { sections: NavSection[]; current: string }) {
  return (
    <nav aria-label="Documentation" className="flex flex-col gap-6 text-sm">
      {sections.map((group) => (
        <div key={group.section}>
          <p className="mb-2 text-xs font-semibold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
            {group.section}
          </p>
          <ul className="flex flex-col gap-0.5">
            {group.pages.map((page) => {
              const active = page.slug === current;
              return (
                <li key={page.slug}>
                  <a
                    href={asset(`/docs/${page.slug}/`)}
                    aria-current={active ? "page" : undefined}
                    className="block rounded-md px-3 py-2.5 no-underline md:py-1.5"
                    style={{
                      background: active ? "var(--glow)" : "transparent",
                      color: active ? "var(--text)" : "var(--text-muted)",
                      fontWeight: active ? 600 : 400,
                    }}
                  >
                    {page.title}
                  </a>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </nav>
  );
}
