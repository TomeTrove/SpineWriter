// Build as a GUI program so no console window opens with the app (debug builds too).
#![windows_subsystem = "windows"]

mod chat;
mod contributors;
mod editor;
mod explorer;
mod markdown_view;
mod mcp;
mod preview;
mod prefs;
mod reader;
mod recent;
mod rename;
mod scripts;
mod search;
mod templates;
mod toast;
mod trace;
mod ui;
mod view;
mod workspace;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
#[cfg(target_os = "macos")]
use std::time::Duration;

#[cfg(target_os = "macos")]
use gpui::Timer;
use gpui::{
    actions, px, size, App, AppContext, Application, Bounds, Focusable, KeyBinding, TitlebarOptions,
    WindowBounds, WindowOptions,
};

use editor::{input, raw, rich};
use workspace::{Cmd, Pending, Workspace};

actions!(app, [Quit]);

/// The EPUB to open at launch: the first argument that names a `.epub` file.
/// Windows and Linux "Open with" pass the file this way. `args` includes the
/// program name, which is skipped.
fn epub_arg(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    args.into_iter().skip(1).map(PathBuf::from).find(|path| is_epub(path))
}

fn is_epub(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("epub"))
}

/// Converts a `file://` URL, as macOS sends for "Open with" and Finder opens,
/// into a path. Returns `None` for other schemes.
fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    // Skip an optional host part; the path starts at the first '/'.
    let path = &rest[rest.find('/')?..];
    Some(PathBuf::from(percent_decode(path)))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod open_tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn picks_the_first_epub_argument() {
        let found = epub_arg(args(&["spinewriter.exe", "C:/books/a.epub", "b.epub"]));
        assert_eq!(found, Some(PathBuf::from("C:/books/a.epub")));
    }

    #[test]
    fn skips_flags_other_files_and_the_program_name() {
        let found = epub_arg(args(&["/usr/bin/spinewriter", "--verbose", "notes.txt", "Book.EPUB"]));
        assert_eq!(found, Some(PathBuf::from("Book.EPUB")));
        // The program name is never a book, even if it ends in .epub.
        assert_eq!(epub_arg(args(&["weird.epub"])), None);
        assert_eq!(epub_arg(args(&["spinewriter.exe"])), None);
    }

    #[test]
    fn file_urls_become_decoded_paths() {
        assert_eq!(
            file_url_to_path("file:///Users/me/My%20Book.epub"),
            Some(PathBuf::from("/Users/me/My Book.epub"))
        );
        assert_eq!(file_url_to_path("file://localhost/tmp/a.epub"), Some(PathBuf::from("/tmp/a.epub")));
        assert_eq!(file_url_to_path("https://example.com/a.epub"), None);
        // A broken escape is kept as written.
        assert_eq!(percent_decode("100%zz"), "100%zz");
    }
}

/// What the command line asks for.
#[derive(Debug, PartialEq)]
enum Launch {
    /// The editor, opening this book when one is named.
    Editor(Option<PathBuf>),
    /// The reader alone, showing this book when one is named. `--reader` or `-r`.
    Reader(Option<PathBuf>),
}

/// Reads the command line. The first `.epub` named opens; `--reader` or `-r`
/// starts the reader instead of the editor.
fn parse_launch(args: Vec<OsString>) -> Launch {
    let reader = args
        .iter()
        .skip(1)
        .any(|arg| matches!(arg.to_str(), Some("--reader") | Some("-r")));
    let file = epub_arg(args);
    if reader {
        Launch::Reader(file)
    } else {
        Launch::Editor(file)
    }
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn editor_is_the_default() {
        assert_eq!(parse_launch(args(&["spinewriter"])), Launch::Editor(None));
        assert_eq!(
            parse_launch(args(&["spinewriter", "book.epub"])),
            Launch::Editor(Some(PathBuf::from("book.epub")))
        );
    }

    #[test]
    fn reader_flag_selects_the_reader_wherever_it_is() {
        assert_eq!(parse_launch(args(&["spinewriter", "--reader"])), Launch::Reader(None));
        assert_eq!(parse_launch(args(&["spinewriter", "-r"])), Launch::Reader(None));
        assert_eq!(
            parse_launch(args(&["spinewriter", "--reader", "book.epub"])),
            Launch::Reader(Some(PathBuf::from("book.epub")))
        );
        assert_eq!(
            parse_launch(args(&["spinewriter", "book.epub", "-r"])),
            Launch::Reader(Some(PathBuf::from("book.epub")))
        );
    }

    #[test]
    fn the_program_name_is_never_a_flag() {
        assert_eq!(parse_launch(args(&["-r"])), Launch::Editor(None));
    }
}

/// Opens the editor window, with the book named on the command line if there is one.
fn open_editor(file: Option<PathBuf>, open_rx: mpsc::Receiver<PathBuf>, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
    let window = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // The menu bar and caption buttons are drawn in the window's own titlebar.
                titlebar: Some(TitlebarOptions {
                    title: Some("SpineWriter".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| Workspace::empty(cx)),
        )
        .unwrap();

    // Closing the window with unsaved changes asks first. The window stays open
    // while the "Save changes?" dialog is showing.
    window
        .update(cx, |_, window, cx| {
            let workspace = cx.entity();
            window.on_window_should_close(cx, move |window, cx| {
                workspace.update(cx, |ws, cx| ws.guard(Pending::CloseWindow, window, cx))
            });
        })
        .unwrap();

    // Ctrl+Q is handled by the workspace (view.rs), so it goes through the unsaved-changes check.
    cx.bind_keys([KeyBinding::new("ctrl-q", Quit, None)]);

    // Start with the empty state unless an EPUB was named on the command line.
    if let Some(path) = file {
        window
            .update(cx, |ws, window, cx| ws.open_epub_path(path, window, cx))
            .unwrap();
    }

    trace::mark("window open");

    // The MCP server starts here when the user has turned it on.
    window
        .update(cx, |ws, window, cx| ws.start_mcp_if_enabled(window, cx))
        .unwrap();

    // Books sent by macOS "Open with" arrive on `open_rx`; open each one in this window.
    // Only macOS delivers them this way, so the poll is skipped elsewhere: a timer that
    // wakes every 200 ms forever keeps the process busy for nothing.
    #[cfg(target_os = "macos")]
    cx.spawn(async move |cx| loop {
        Timer::after(Duration::from_millis(200)).await;
        while let Ok(path) = open_rx.try_recv() {
            let _ = window.update(cx, |ws, window, cx| ws.open_epub_path(path, window, cx));
        }
    })
    .detach();
    #[cfg(not(target_os = "macos"))]
    drop(open_rx);

    cx.activate(true);
}

/// Opens the reader alone, with the book named on the command line if there is one.
/// Closing it ends the app, since there is no editor window to return to.
fn open_standalone_reader(file: Option<PathBuf>, cx: &mut App) {
    // There is no editor to check for unsaved changes, so Ctrl+Q just quits.
    cx.bind_keys([KeyBinding::new("ctrl-q", Quit, None)]);
    cx.on_action(|_: &Quit, cx| cx.quit());

    let bounds = Bounds::centered(None, size(px(1000.0), px(760.0)), cx);
    // The window opens at once with no book; a book named on the command line is read
    // in the background and shown when it is ready, so a large file does not delay the window.
    let handle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Reader".into()),
                    // The reader draws its own title bar with its menus.
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            },
            move |window, cx| {
                let reader = cx.new(|cx| reader::Reader::own(None, None, cx));
                window.focus(&reader.focus_handle(cx));
                reader
            },
        )
        .unwrap();
    if let Some(path) = file {
        cx.spawn(async move |cx| {
            let job = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    spine_epub::import_epub(&job)
                        .map(|(project, _)| project)
                        .map_err(|err| err.to_string())
                })
                .await;
            trace::mark("reader book read");
            let _ = cx.update(|cx| {
                handle.update(cx, |reader, _window, cx| reader.finish_import(path, result, cx))
            });
        })
        .detach();
    }
    cx.on_window_closed(|cx| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    cx.activate(true);
}

fn main() {
    trace::start();
    let launch = parse_launch(std::env::args_os().collect());
    let app = Application::new();

    // macOS delivers "Open with" and Finder opens as URLs. The handler runs
    // outside the UI, so it queues the paths for the window to pick up.
    let (open_tx, open_rx) = mpsc::channel::<PathBuf>();
    app.on_open_urls(move |urls| {
        for path in urls.iter().filter_map(|url| file_url_to_path(url)) {
            if is_epub(&path) {
                let _ = open_tx.send(path);
            }
        }
    });

    app.run(move |cx: &mut App| {
        trace::mark("app running");
        input::bind_keys(cx);
        rich::bind_keys(cx);
        raw::bind_keys(cx);
        workspace::bind_keys(cx);

        match launch {
            Launch::Editor(file) => open_editor(file, open_rx, cx),
            Launch::Reader(file) => open_standalone_reader(file, cx),
        }
    });
}
