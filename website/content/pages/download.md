---
title: "Download"
description: "Download SpineWriter for Windows, macOS or Linux."
---

# Download

Choose the installer for your system. The list comes from the latest published release on GitHub.


## Installing

### Windows

Run the `-setup.exe` file, or the `.msi` if your organisation uses MSI installers. Windows may show a **Windows protected your PC** warning, because the installer is not code-signed yet. Choose **More info**, then **Run anyway**.

### macOS

Open the `.dmg` and drag SpineWriter to Applications. Because the app is not notarised yet, macOS may refuse to open it the first time. Open **Applications**, right-click SpineWriter, choose **Open**, then **Open** again in the dialog. Pick the Apple silicon build on Apple silicon Macs, and the Intel build on Intel Macs.

### Linux

- **AppImage**: make the file executable (`chmod +x SpineWriter*.AppImage`) and run it.
- **.deb**: install with your package manager, for example `sudo apt install ./SpineWriter*.deb`.
- **.rpm**: install with `sudo dnf install ./SpineWriter*.rpm`.

On Linux, playing AAC audio needs the system's GStreamer AAC plugins.

## Build it yourself

The source is on [GitHub](https://github.com/KeeganBruer/SpineWriter). Building needs Node.js 24, Rust and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system. See the README for the commands.
