// Build as a GUI program so no console window opens with the app (debug builds too).
#![windows_subsystem = "windows"]

mod contributors;
mod editor;
mod explorer;
mod ui;
mod view;
mod workspace;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use gpui::{
    actions, px, size, App, AppContext, Application, Bounds, KeyBinding, TitlebarOptions, Timer,
    WindowBounds, WindowOptions,
};

use editor::{input, raw, rich};
use workspace::{Cmd, View, Workspace};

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

fn main() {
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
        input::bind_keys(cx);
        rich::bind_keys(cx);
        raw::bind_keys(cx);
        workspace::bind_keys(cx);
        cx.bind_keys([KeyBinding::new("ctrl-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());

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
                |_, cx| cx.new(|_| Workspace::new(workspace::sample_project(), None)),
            )
            .unwrap();

        let launch_epub = epub_arg(std::env::args_os());
        window
            .update(cx, |ws, window, cx| match launch_epub {
                Some(path) => ws.import_epub_path(path, window, cx),
                None => {
                    if let Some(first) = ws.project.chapters.first().map(|c| c.href.clone()) {
                        ws.run(Cmd::OpenChapter(first, View::Pretty), window, cx);
                    }
                }
            })
            .unwrap();

        // Books sent by macOS "Open with" arrive on `open_rx`; open each one in this window.
        cx.spawn(async move |cx| loop {
            Timer::after(Duration::from_millis(200)).await;
            while let Ok(path) = open_rx.try_recv() {
                let _ = window.update(cx, |ws, window, cx| ws.import_epub_path(path, window, cx));
            }
        })
        .detach();

        cx.activate(true);
    });
}
