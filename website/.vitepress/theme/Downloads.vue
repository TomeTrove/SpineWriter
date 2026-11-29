<script setup lang="ts">
import { onMounted, ref } from "vue";

const REPO = "KeeganBruer/SpineWriter";
const RELEASES = `https://github.com/${REPO}/releases`;

interface Asset {
  name: string;
  browser_download_url: string;
}
interface Release {
  tag_name: string;
  published_at: string;
  assets: Asset[];
}

type Platform = "windows" | "mac" | "linux";

interface Row {
  platform: Platform;
  label: string;
  note?: string;
  files: { name: string; url: string }[];
}

// Matches the installers tauri-action uploads (see .github/workflows/release.yml).
const PATTERNS: { platform: Platform; label: string; note?: string; match: RegExp }[] = [
  { platform: "windows", label: "Windows installer", note: "Recommended", match: /-setup\.exe$/i },
  { platform: "windows", label: "Windows MSI", match: /\.msi$/i },
  { platform: "mac", label: "macOS (Apple silicon)", match: /aarch64\.dmg$/i },
  { platform: "mac", label: "macOS (Intel)", match: /x64\.dmg$/i },
  { platform: "linux", label: "Linux AppImage", note: "Mark it executable first", match: /\.AppImage$/i },
  { platform: "linux", label: "Linux .deb", match: /\.deb$/i },
  { platform: "linux", label: "Linux .rpm", match: /\.rpm$/i },
];

const status = ref<"loading" | "ready" | "none" | "error">("loading");
const release = ref<Release | null>(null);
const rows = ref<Row[]>([]);
const yours = ref<Platform | null>(null);

function detectPlatform(): Platform | null {
  const ua = navigator.userAgent;
  if (/Windows/i.test(ua)) return "windows";
  if (/Mac/i.test(ua)) return "mac";
  if (/Linux/i.test(ua)) return "linux";
  return null;
}

function buildRows(assets: Asset[]): Row[] {
  return PATTERNS.flatMap((p) => {
    const files = assets
      .filter((a) => p.match.test(a.name))
      .map((a) => ({ name: a.name, url: a.browser_download_url }));
    return files.length ? [{ platform: p.platform, label: p.label, note: p.note, files }] : [];
  });
}

onMounted(async () => {
  yours.value = detectPlatform();
  try {
    const response = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
      headers: { Accept: "application/vnd.github+json" },
    });
    // 404 means there is no published release yet (releases are published as drafts first).
    if (response.status === 404) {
      status.value = "none";
      return;
    }
    if (!response.ok) throw new Error(`GitHub returned ${response.status}`);
    const data = (await response.json()) as Release;
    release.value = data;
    rows.value = buildRows(data.assets);
    status.value = rows.value.length ? "ready" : "none";
  } catch {
    status.value = "error";
  }
});

function isYours(row: Row): boolean {
  return yours.value === row.platform;
}

function dateText(iso: string): string {
  return new Date(iso).toLocaleDateString(undefined, { year: "numeric", month: "long", day: "numeric" });
}
</script>

<template>
  <div class="downloads">
    <p v-if="status === 'loading'" class="muted">Looking for the latest release…</p>

    <template v-else-if="status === 'ready' && release">
      <p class="muted">
        Version {{ release.tag_name }}, published {{ dateText(release.published_at) }}.
      </p>
      <table>
        <thead>
          <tr>
            <th>Platform</th>
            <th>Download</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in rows" :key="row.label" :class="{ yours: isYours(row) }">
            <td>
              {{ row.label }}
              <span v-if="isYours(row)" class="badge">your system</span>
              <div v-if="row.note" class="note">{{ row.note }}</div>
            </td>
            <td>
              <a v-for="file in row.files" :key="file.name" :href="file.url" class="file">{{ file.name }}</a>
            </td>
          </tr>
        </tbody>
      </table>
      <p><a :href="RELEASES">All releases and release notes</a></p>
    </template>

    <div v-else class="fallback">
      <p v-if="status === 'none'">
        There is no published release yet. Installers appear here once a release is published.
      </p>
      <p v-else>Could not reach GitHub to look up the latest release.</p>
      <p>
        <a class="button" :href="RELEASES">See all releases</a>
      </p>
    </div>
  </div>
</template>

<style scoped>
.muted {
  color: var(--vp-c-text-2);
}

table {
  width: 100%;
  border-collapse: collapse;
  margin: 12px 0 16px;
  font-size: 0.95em;
}

th,
td {
  text-align: left;
  padding: 10px 12px;
  border-bottom: 1px solid var(--vp-c-divider);
  vertical-align: top;
}

tr.yours td:first-child {
  font-weight: 600;
}

.badge {
  margin-left: 6px;
  padding: 1px 8px;
  border-radius: 10px;
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-brand-1);
  font-size: 0.8em;
  font-weight: 600;
}

.note {
  color: var(--vp-c-text-2);
  font-size: 0.85em;
  font-weight: 400;
}

.file {
  display: block;
  font-family: var(--vp-font-family-mono);
  font-size: 0.85em;
  word-break: break-all;
}

.button {
  display: inline-block;
  padding: 6px 14px;
  border-radius: 6px;
  background: var(--vp-c-brand-1);
  color: #fff;
  text-decoration: none;
}
</style>
