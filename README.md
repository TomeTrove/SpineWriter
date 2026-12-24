# SpineWriter

SpineWriter is a desktop editor for EPUB books. Open an EPUB, edit its chapters, metadata
and files, and save it back. It is built to keep what it does not edit: links, read-aloud
timing, fonts, and package details come back as they were.

Website: [SpineWriter.org](https://SpineWriter.org)

## Download

Get the latest build for Windows, macOS or Linux from the
[Releases page](https://github.com/TomeTrove/SpineWriter/releases), or from
[SpineWriter.org](https://SpineWriter.org/download).

## Build from source

You need a stable [Rust](https://rustup.rs) toolchain.

```sh
git clone https://github.com/TomeTrove/SpineWriter.git
cd SpineWriter
cargo run --release -p spinewriter
```

On Linux, the window system libraries listed in
[`.github/workflows/release.yml`](.github/workflows/release.yml) are needed first.

## Documentation

- [The source editor](docs/editor.md)
- [Scripting books](docs/scripting.md)
- [Letting an AI assistant work on a book (MCP)](docs/mcp.md)

## Project layout

| Crate | What it does |
| --- | --- |
| `spinewriter` | The desktop app |
| `spinewriter-mcp` | A bridge that lets AI assistants talk to the running app |
| `spine-epub` | Reads and writes EPUB files |
| `spine-doc` | The chapter model and XHTML handling |
| `spine-format` | Shared formatting code |
| `spine-script` | The scripting API for books |

## Contributing

Issues and pull requests are welcome. Run the tests before opening a pull request:

```sh
cargo test --workspace
```

## License

SpineWriter is free software under the
[GNU General Public License v3.0 only](LICENSE).
