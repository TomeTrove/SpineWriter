// Build as a GUI program so no console window opens with the app (debug builds too).
#![windows_subsystem = "windows"]

mod contributors;
mod editor;
mod explorer;
mod ui;
mod view;
mod workspace;

use gpui::{
    actions, px, size, App, AppContext, Application, Bounds, KeyBinding, TitlebarOptions, WindowBounds,
    WindowOptions,
};

use editor::{input, raw, rich};
use workspace::{Cmd, View, Workspace};

actions!(app, [Quit]);

fn main() {
    Application::new().run(|cx: &mut App| {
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

        window
            .update(cx, |ws, window, cx| {
                if let Some(first) = ws.project.chapters.first().map(|c| c.href.clone()) {
                    ws.run(Cmd::OpenChapter(first, View::Pretty), window, cx);
                }
            })
            .unwrap();
        cx.activate(true);
    });
}
