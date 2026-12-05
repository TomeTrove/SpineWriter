import type { Metadata } from "next";
import { Header } from "@/components/Header.tsx";
import { Footer } from "@/components/Footer.tsx";
import { SAMPLES, sampleSize, type Sample, type SampleGroup } from "@/lib/samples.ts";
import { asset } from "@/lib/paths.ts";

export const metadata: Metadata = {
  title: "Samples",
  description: "Free, open source sample EPUBs to try in SpineWriter: a novel, poetry, comics, a picture book and more.",
};

const GROUPS: SampleGroup[] = ["Text", "Comics", "Audio"];

function Card({ sample }: { sample: Sample }) {
  const size = sampleSize(sample.file);
  const available = sample.file !== null;
  const count = sample.chapters ? ` · ${sample.chapters} ${sample.group === "Comics" ? "episodes" : "chapters"}` : "";
  return (
    <li className="flex flex-col overflow-hidden rounded-xl border" style={{ borderColor: "var(--border)", background: "var(--bg-card)" }}>
      {sample.thumb ? (
        <img src={asset(`/samples/thumbs/${sample.thumb}`)} alt={`Cover of ${sample.title}`} width={480} height={720} loading="lazy" className="h-auto w-full" />
      ) : (
        <div className="flex aspect-[2/3] items-center justify-center text-sm" style={{ background: "var(--bg-soft)", color: "var(--text-muted)" }}>
          Cover coming soon
        </div>
      )}
      <div className="flex flex-1 flex-col gap-2 p-5">
        <p className="text-xs font-semibold uppercase tracking-wider" style={{ color: "var(--teal)" }}>
          {sample.kind}
          {count}
        </p>
        <h3 className="text-lg font-semibold">{sample.title}</h3>
        <p className="text-sm leading-relaxed" style={{ color: "var(--text-muted)" }}>
          {sample.blurb}
        </p>
        <div className="mt-auto flex items-center justify-between gap-3 pt-3">
          {available ? (
            <>
              <span className="text-xs" style={{ color: "var(--text-muted)" }}>{size}</span>
              <a className="button primary" href={asset(`/samples/${sample.file}`)} download>
                Download
              </a>
            </>
          ) : (
            <>
              <span className="text-xs" style={{ color: "var(--text-muted)" }}>{sample.comingSoon}</span>
              <span className="button" aria-disabled="true" style={{ opacity: 0.5, cursor: "not-allowed" }}>
                Download
              </span>
            </>
          )}
        </div>
      </div>
    </li>
  );
}

export default function SamplesPage() {
  return (
    <>
      <Header />
      <main className="mx-auto max-w-6xl px-5 py-14">
        <h1 className="text-3xl font-bold tracking-tight sm:text-4xl">Sample books</h1>
        <p className="mt-3 max-w-2xl text-lg" style={{ color: "var(--text-muted)" }}>
          Short stories to try the Reader, the editor and scripts. Download one and open it in SpineWriter.
        </p>
        <div className="mt-6 rounded-xl border p-5" style={{ borderColor: "var(--border)", background: "var(--glow)" }}>
          <p className="font-semibold">Open source, free to use</p>
          <p className="mt-1 text-sm" style={{ color: "var(--text-muted)" }}>
            Every sample on this page is open source and free to use. Download them, open them, change them and share them as you like.
          </p>
        </div>

        {GROUPS.map((group) => {
          const items = SAMPLES.filter((s) => s.group === group);
          return (
            <section key={group} className="mt-14">
              <h2 className="mb-6 text-2xl font-bold">{group}</h2>
              <ul className="grid gap-6 sm:grid-cols-2 lg:grid-cols-3">
                {items.map((sample) => (
                  <Card key={sample.slug} sample={sample} />
                ))}
              </ul>
            </section>
          );
        })}
      </main>
      <Footer />
    </>
  );
}
