import { Header } from "@/components/Header.tsx";
import { Hero } from "@/components/Hero.tsx";
import { FeatureCards } from "@/components/FeatureCards.tsx";
import { Showcase } from "@/components/Showcase.tsx";
import { Footer } from "@/components/Footer.tsx";
import { asset } from "@/lib/paths.ts";
import { SITE } from "@/site.config.ts";

export default function Home() {
  return (
    <>
      <Header />
      <main>
        <Hero />

        <section id="features" className="mx-auto max-w-6xl px-5 py-20">
          <h2 className="mb-3 text-center text-3xl font-bold md:text-4xl">Everything in one editor</h2>
          <p className="mx-auto mb-12 max-w-2xl text-center" style={{ color: "var(--text-muted)" }}>
            Edit the book's files, read and listen to it, and change it with scripts. Nothing is saved until you choose to.
          </p>
          <FeatureCards />
        </section>

        <section id="screens" className="mx-auto max-w-6xl px-5 py-20">
          <h2 className="mb-12 text-center text-3xl font-bold md:mb-16 md:text-4xl">See it at work</h2>
          <Showcase />
        </section>

        <section className="mx-auto max-w-4xl px-5 pb-24 text-center">
          <div className="rounded-2xl border p-6 sm:p-10" style={{ borderColor: "var(--border)", background: "var(--glow)" }}>
            <h2 className="text-3xl font-bold">Ready to open a book?</h2>
            <p className="mx-auto mt-3 max-w-xl" style={{ color: "var(--text-muted)" }}>
              SpineWriter runs on Windows, macOS and Linux. The installers are on the download page.
            </p>
            <div className="mt-7 flex flex-wrap justify-center gap-3">
              <a className="button primary" href={asset("/download/")}>Download</a>
              <a className="button" href={asset("/docs/getting-started/")}>Read the docs</a>
              <a className="button" href={SITE.discord} target="_blank" rel="noreferrer">Join the Discord</a>
            </div>
            <p className="mt-6 text-sm" style={{ color: "var(--text-muted)" }}>
              Get help and talk with other users on the{" "}
              <a href={SITE.discord} target="_blank" rel="noreferrer">SpineWriter Discord</a>, or see the{" "}
              <a href={asset("/docs/getting-started/")}>getting started guide</a> first.
            </p>
          </div>
        </section>
      </main>
      <Footer />
    </>
  );
}
