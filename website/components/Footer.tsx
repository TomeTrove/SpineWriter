import { SITE } from "@/site.config.ts";
import { asset } from "@/lib/paths.ts";

export function Footer() {
  return (
    <footer className="mt-24 border-t" style={{ borderColor: "var(--border)" }}>
      <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4 px-5 py-8 text-sm" style={{ color: "var(--text-muted)" }}>
        <p>{SITE.name} is open source. © {new Date().getFullYear()}</p>
        <nav className="flex flex-wrap gap-x-5 gap-y-2" aria-label="Footer">
          <a className="py-1" href={asset("/docs/getting-started/")}>Docs</a>
          <a className="py-1" href={asset("/download/")}>Download</a>
          <a className="py-1" href={asset("/samples/")}>Samples</a>
          <a className="py-1" href={SITE.discord} target="_blank" rel="noreferrer">Discord</a>
          <a className="py-1" href={SITE.repo} target="_blank" rel="noreferrer">GitHub</a>
        </nav>
      </div>
    </footer>
  );
}
