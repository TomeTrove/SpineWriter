# SpineWriter

A fast, code-level EPUB editor (XHTML, CSS, OPF) built with Tauri 2, Svelte 5 and Vite.

Website, downloads and user guide: https://keeganbruer.github.io/SpineWriter/

The site's source is in `website/` (Next.js, exported as static files). Run it with `npm ci && npm run dev` in that folder, and build it with `npm run build`.

## Supported formats

- **EPUB:** open, browse, edit (XHTML, CSS, OPF, text), edit metadata, read in the Reader tab, and save or save as.
- **Audio:** mp3, wav, m4a, m4b (plus aac, ogg, opus and flac where the system plays them). Audio appears in the Reader as its own item, with a bottom sheet for playback and chapters (m4a/m4b chapters, remembered position). Standalone files opened with File > Open and audio-only items in an EPUB behave the same way.
- **Video:** mp4, m4v, webm, ogv and mov (as the system plays them). Videos appear in the Reader as items with a ▶ marker, play in the main area with the same bottom sheet, and can be opened with File > Open or shown in the Files tab. A video inside a chapter plays in the page.
- **Large videos inside an EPUB** are unpacked to the app's cache folder before they play (needs free disk space about the size of the video; one video at a time; the folder is emptied when the app starts and exits). This is what makes seeking fast.
- **Read-aloud (EPUB 3 media overlays):** chapters with a media overlay are read sentence by sentence, with the current sentence highlighted. Click a sentence to jump to it, use the sentence controls, or change the speed.

- **Files:** select files (Ctrl/Shift+click), rename them in place (F2), move them (drag onto a folder, or Move to…), delete them (Del), and select, rename, move or delete whole folders too, delete them (Del), and create chapters, empty text files, folders, or add files from disk. Links in the book, the manifest and the spine are updated to match. Changes are written on Save; Discard reopens the book as it is on disk. Reader and read-aloud show the saved book until you save.
- **Find & Replace:** search every text file in the book (unsaved edits included), with match case, whole word, and regex (`$1`, `$<name>` in replacements). Click a match to open it, replace one match, all matches in a file, or all matches in the book. Replacements are unsaved edits until you save.
- **Scripts:** run small TypeScript scripts over the open book from the Scripts tab (or File > Run Script…). See [Scripts](#scripts).

Audio playback relies on the system web view.

## Scripts

Scripts are TypeScript files in a scripts folder (default: the app data folder's `scripts` folder; change it in **Settings > General**). They use the same API as the epub-scripter CLI, so most existing scripts run unchanged:

```ts
import { defineScript } from "spinewriter"; // "epub-scripter" works too

export default defineScript(async (epub, ctx) => {
  ctx.log(epub.title, epub.authors);
  epub.setMeta("publisher", "Me");
  await epub.forEachChapter(async (chapter) => {
    const $ = await chapter.dom(); // editable cheerio DOM; calling dom() marks the chapter for saving
    $("img").remove();
  });
  await epub.replaceText("colour", "color");
});
```

- Scripts run in a sandbox: a separate worker with no network, no file system and no access to the app. They may import `epub-scripter`/`spinewriter`, `cheerio` and `yaml`.
- Changes become **unsaved edits**: they appear as dirty files, you can review them, and Save or discard them as usual. A dry run shows what would change without applying it.
- `ctx.exportFile(name, text)` writes a file next to the open book (for example a glossary). It asks before replacing an existing file.
- Cancel stops a run immediately and applies nothing. If you edit a file while a script runs, that file is skipped rather than overwritten.
- Scripts can read and write text entries (chapters, the OPF, stylesheets). Binary files cannot be written or removed yet.
- `spinewriter.d.ts` in the scripts folder gives editors type checking for the API.

Scripts that use `node:fs` or `node:path` need changing to `ctx.exportFile`; the Scripts tab says so when it happens. On Windows (WebView2), mp3, wav and AAC (m4a/m4b) play out of the box. On macOS and Linux, AAC support depends on the system's media codecs (on Linux, GStreamer's AAC plugins).

## Development

Requirements: Node 24, Rust (stable), and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```sh
npm install
npm run tauri dev      # run the app with hot reload
npm run check          # type-check the Svelte/TypeScript code
npm run build          # build the frontend into dist/
cargo test --manifest-path src-tauri/Cargo.toml
```

## Releases

Push a tag such as `v0.1.0` and `.github/workflows/release.yml` builds installers for Windows, macOS (Apple Silicon and Intel) and Linux, and attaches them to a draft GitHub Release.

The tag is the version: the release workflow sets `package.json`, `package-lock.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock` to the tag's version before it builds. To change the version in the repository ahead of a release, run `npm run set-version -- 0.4.0`; `node scripts/set-version.mjs --check` confirms the files agree (CI runs this check).

Keep the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` in sync. Keep the Tauri npm packages (`@tauri-apps/api`, `@tauri-apps/cli`) and the Rust `tauri` crate on the same minor version (currently 2.12).
