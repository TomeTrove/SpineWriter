// Which release file goes with which system. The names match the installers tauri-action uploads
// (see .github/workflows/release.yml).

export type Platform = "windows" | "mac" | "linux";

export interface Asset {
  name: string;
  browser_download_url: string;
}

export interface Row {
  platform: Platform;
  label: string;
  note?: string;
  files: { name: string; url: string }[];
}

export const PATTERNS: { platform: Platform; label: string; note?: string; match: RegExp }[] = [
  { platform: "windows", label: "Windows installer", note: "Recommended", match: /-setup\.exe$/i },
  { platform: "windows", label: "Windows MSI", match: /\.msi$/i },
  { platform: "mac", label: "macOS (Apple silicon)", match: /aarch64\.dmg$/i },
  { platform: "mac", label: "macOS (Intel)", match: /x64\.dmg$/i },
  { platform: "linux", label: "Linux AppImage", note: "Mark it executable first", match: /\.AppImage$/i },
  { platform: "linux", label: "Linux .deb", match: /\.deb$/i },
  { platform: "linux", label: "Linux .rpm", match: /\.rpm$/i },
];

/** One row per kind of installer that the release has. */
export function buildRows(assets: Asset[]): Row[] {
  return PATTERNS.flatMap((p) => {
    const files = assets
      .filter((a) => p.match.test(a.name))
      .map((a) => ({ name: a.name, url: a.browser_download_url }));
    return files.length ? [{ platform: p.platform, label: p.label, note: p.note, files }] : [];
  });
}

/** The platform of a browser's user-agent string, or null when it is not one of the three. */
export function platformOf(userAgent: string): Platform | null {
  if (/Windows/i.test(userAgent)) return "windows";
  if (/Mac/i.test(userAgent)) return "mac";
  if (/Linux/i.test(userAgent)) return "linux";
  return null;
}
