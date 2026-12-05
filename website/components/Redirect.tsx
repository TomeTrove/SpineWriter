import { asset } from "@/lib/paths.ts";

/**
 * A page that moves to another address. A static site cannot send a real redirect, so the page sends the
 * browser on with a refresh, and keeps a link for anyone whose browser does not follow it.
 */
export function Redirect({ to, label }: { to: string; label: string }) {
  const target = asset(to);
  return (
    <main className="mx-auto max-w-xl px-5 py-24 text-center">
      <meta httpEquiv="refresh" content={`0; url=${target}`} />
      <p style={{ color: "var(--text-muted)" }}>
        This page has moved to <a href={target}>{label}</a>.
      </p>
    </main>
  );
}
