"use client";

import { useEffect, useState } from "react";
import { SITE } from "@/site.config.ts";
import { buildRows, platformOf, type Asset, type Platform, type Row } from "@/lib/downloads.ts";

const RELEASES = `${SITE.repo}/releases`;
const API = `https://api.github.com/repos/${SITE.repo.replace("https://github.com/", "")}/releases/latest`;

interface Release {
  tag_name: string;
  published_at: string;
  assets: Asset[];
}

type State =
  | { status: "loading" }
  | { status: "ready"; release: Release; rows: Row[] }
  | { status: "none" }
  | { status: "error" };

/** The latest release's installers, with the one for this system highlighted. */
export function DownloadList() {
  const [state, setState] = useState<State>({ status: "loading" });
  const [yours, setYours] = useState<Platform | null>(null);

  useEffect(() => {
    setYours(platformOf(navigator.userAgent));
    fetch(API, { headers: { Accept: "application/vnd.github+json" } })
      .then(async (response) => {
        // 404 means there is no published release yet (releases are published as drafts first).
        if (response.status === 404) return setState({ status: "none" });
        if (!response.ok) throw new Error(String(response.status));
        const release = (await response.json()) as Release;
        const rows = buildRows(release.assets);
        setState(rows.length ? { status: "ready", release, rows } : { status: "none" });
      })
      .catch(() => setState({ status: "error" }));
  }, []);

  if (state.status === "loading") {
    return <p style={{ color: "var(--text-muted)" }}>Looking for the latest release…</p>;
  }
  if (state.status !== "ready") {
    return (
      <div className="flex flex-col gap-4">
        <p>
          {state.status === "none"
            ? "There is no published release yet. Installers appear here once a release is published."
            : "Could not reach GitHub to look up the latest release."}
        </p>
        <p>
          <a className="button primary" href={RELEASES} target="_blank" rel="noreferrer">See all releases</a>
        </p>
      </div>
    );
  }

  const { release, rows } = state;
  const date = new Date(release.published_at).toLocaleDateString(undefined, { year: "numeric", month: "long", day: "numeric" });
  return (
    <div>
      <p className="mb-4 text-sm" style={{ color: "var(--text-muted)" }}>
        Version {release.tag_name}, published {date}.
      </p>
      <div className="overflow-x-auto rounded-xl border" style={{ borderColor: "var(--border)" }}>
        <table className="w-full border-collapse text-sm">
          <thead style={{ background: "var(--bg-soft)" }}>
            <tr>
              <th className="px-4 py-2 text-left">Platform</th>
              <th className="px-4 py-2 text-left">Download</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => {
              const mine = yours === row.platform;
              return (
                <tr key={row.label} className="border-t" style={{ borderColor: "var(--border)", background: mine ? "var(--glow)" : "transparent" }}>
                  <td className="px-4 py-3 align-top" style={{ fontWeight: mine ? 600 : 400 }}>
                    {row.label}
                    {mine && <span className="ml-2 rounded-full px-2 py-0.5 text-xs" style={{ background: "var(--accent)", color: "#fff" }}>your system</span>}
                    {row.note && <div className="text-xs" style={{ color: "var(--text-muted)" }}>{row.note}</div>}
                  </td>
                  <td className="px-4 py-3 align-top">
                    {row.files.map((file) => (
                      <a key={file.name} href={file.url} className="block break-all font-mono text-xs">{file.name}</a>
                    ))}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      <p className="mt-4 text-sm">
        <a href={RELEASES} target="_blank" rel="noreferrer">All releases and release notes</a>
      </p>
    </div>
  );
}
