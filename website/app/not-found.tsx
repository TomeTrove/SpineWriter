import { Header } from "@/components/Header.tsx";
import { Footer } from "@/components/Footer.tsx";
import { asset } from "@/lib/paths.ts";

export default function NotFound() {
  return (
    <>
      <Header />
      <main className="mx-auto max-w-xl px-5 py-24 text-center">
        <h1 className="text-4xl font-bold">Page not found</h1>
        <p className="mt-3" style={{ color: "var(--text-muted)" }}>
          The page you were looking for is not here. The documentation has the guides.
        </p>
        <div className="mt-8 flex justify-center gap-3">
          <a className="button primary" href={asset("/")}>Home</a>
          <a className="button" href={asset("/docs/getting-started/")}>Documentation</a>
        </div>
      </main>
      <Footer />
    </>
  );
}
