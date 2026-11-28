# SpineWriter

A fast, code-level EPUB editor (XHTML, CSS, OPF) built with Tauri 2, Svelte 5 and Vite.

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
