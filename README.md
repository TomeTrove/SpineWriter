# SpineWriter

A fast, code-level EPUB editor (XHTML, CSS, OPF) built with Tauri 2, Svelte 5 and Vite.

## Supported formats

- **EPUB:** open, browse, edit (XHTML, CSS, OPF, text), edit metadata, read in the Reader tab, and save or save as.
- **Audio:** mp3, wav, m4a, m4b (plus aac, ogg, opus and flac where the system plays them). Audio appears in the Reader as its own item, with a bottom sheet for playback and chapters (m4a/m4b chapters, remembered position). Standalone files opened with File > Open and audio-only items in an EPUB behave the same way.
- **Video:** mp4, m4v, webm, ogv and mov (as the system plays them). Videos appear in the Reader as items with a ▶ marker, play in the main area with the same bottom sheet, and can be opened with File > Open or shown in the Files tab. A video inside a chapter plays in the page.
- **Large videos inside an EPUB** are unpacked to the app's cache folder before they play (needs free disk space about the size of the video; one video at a time; the folder is emptied when the app starts and exits). This is what makes seeking fast.
- **Read-aloud (EPUB 3 media overlays):** chapters with a media overlay are read sentence by sentence, with the current sentence highlighted. Click a sentence to jump to it, use the sentence controls, or change the speed.

Audio playback relies on the system web view. On Windows (WebView2), mp3, wav and AAC (m4a/m4b) play out of the box. On macOS and Linux, AAC support depends on the system's media codecs (on Linux, GStreamer's AAC plugins).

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

Keep the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` in sync. Keep the Tauri npm packages (`@tauri-apps/api`, `@tauri-apps/cli`) and the Rust `tauri` crate on the same minor version (currently 2.12).
