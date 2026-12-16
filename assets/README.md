# SpineWriter assets

Brand mark: a quill writing on a spine (vertebrae that double as book spine).

## Source

`source/quill-bw.svg` is the black-and-white quill artwork. Edit the quill there, then rebuild. The SVG masters below are generated from it by `build-assets.mjs`, so don't hand-edit them.

## Masters (generated)

| File | Use |
| --- | --- |
| `icon.svg` | Full-colour app icon, rounded square |
| `icon-mark.svg` | Mark only, transparent background |
| `icon-mono.svg` | Single-colour silhouette for tiny or monochrome use |
| `icon-maskable.svg` | Android adaptive icon, full bleed, mark in the safe zone |
| `social-cover.svg` | GitHub social preview, 1280x640 |

## Generated (`dist/`)

| File | Use |
| --- | --- |
| `icon-16/32/48/64/128/256/512/1024.png` | Store listings, app manifests, favicons |
| `apple-touch-icon-180.png` | iOS home screen |
| `icon-maskable-512.png` | Android / PWA maskable icon |
| `icon-mono-16.png`, `icon-mono-32.png` | Tray and tiny UI |
| `icon.ico` | Windows executable (16, 32, 48, 64, 128, 256 px) |
| `social-cover.png` | GitHub repo social preview |

## Rebuild

```sh
cd assets
npm install --no-save @resvg/resvg-js
node build-assets.mjs
```

The GitHub social preview is set manually: repo Settings -> Social preview -> upload `dist/social-cover.png`.
