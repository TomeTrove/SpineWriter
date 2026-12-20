//! The reader's settings: theme, text size and column width. They are kept in a
//! small text file in the user's config folder, and every reader window shares
//! one copy of them.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// The reading page's colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

/// How large the body text is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextSize {
    Small,
    #[default]
    Normal,
    Large,
}

impl TextSize {
    /// The factor the editor's text sizes and spacing are multiplied by.
    pub fn scale(self) -> f32 {
        match self {
            TextSize::Small => 0.9,
            TextSize::Normal => 1.0,
            TextSize::Large => 1.2,
        }
    }
}

/// How wide the reading column is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Width {
    Narrow,
    #[default]
    Normal,
    Wide,
}

impl Width {
    /// The column width in pixels.
    pub fn column(self) -> f32 {
        match self {
            Width::Narrow => 600.0,
            Width::Normal => 720.0,
            Width::Wide => 900.0,
        }
    }
}

/// The model the chat asks Claude Code for. `Default` leaves the choice to the CLI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatModel {
    #[default]
    Default,
    Sonnet,
    Opus,
    Haiku,
}

impl ChatModel {
    /// The alias the `claude` CLI takes with `--model`, or `None` for its default.
    pub fn alias(self) -> Option<&'static str> {
        match self {
            ChatModel::Default => None,
            ChatModel::Sonnet => Some("sonnet"),
            ChatModel::Opus => Some("opus"),
            ChatModel::Haiku => Some("haiku"),
        }
    }

    fn key(self) -> &'static str {
        match self {
            ChatModel::Default => "default",
            ChatModel::Sonnet => "sonnet",
            ChatModel::Opus => "opus",
            ChatModel::Haiku => "haiku",
        }
    }
}

/// Whether typing `>` after an opening tag in markup adds the closing tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TagClose {
    #[default]
    On,
    Off,
}

/// The indentation the source formatter uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormatIndent {
    #[default]
    Spaces2,
    Spaces4,
    Spaces8,
    Tab,
}

impl FormatIndent {
    pub fn indent(self) -> spine_format::Indent {
        match self {
            FormatIndent::Spaces2 => spine_format::Indent::Spaces(2),
            FormatIndent::Spaces4 => spine_format::Indent::Spaces(4),
            FormatIndent::Spaces8 => spine_format::Indent::Spaces(8),
            FormatIndent::Tab => spine_format::Indent::Tab,
        }
    }

    fn key(self) -> &'static str {
        match self {
            FormatIndent::Spaces2 => "2",
            FormatIndent::Spaces4 => "4",
            FormatIndent::Spaces8 => "8",
            FormatIndent::Tab => "tab",
        }
    }
}

/// Whether inline elements such as links share the line of their text, or each
/// gets a line of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormatInline {
    #[default]
    Flow,
    OwnLine,
}

impl FormatInline {
    pub fn inline(self) -> spine_format::Inline {
        match self {
            FormatInline::Flow => spine_format::Inline::Flow,
            FormatInline::OwnLine => spine_format::Inline::OwnLine,
        }
    }

    fn key(self) -> &'static str {
        match self {
            FormatInline::Flow => "flow",
            FormatInline::OwnLine => "own",
        }
    }
}

/// One choice from the formatting options on the Editor settings page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatSetting {
    Indent(FormatIndent),
    Wrap(Option<usize>),
    Inline(FormatInline),
    /// Whether the source editor wraps long lines.
    EditorWrap(bool),
    /// Whether typing `>` in markup closes the tag.
    EditorTagClose(TagClose),
}

/// All the reader's settings. The default is the look the reader has always had.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    pub theme: Theme,
    pub text: TextSize,
    pub width: Width,
    /// Whether the MCP server (for AI assistants) starts with the app. Off by default.
    pub mcp: bool,
    /// The model the chat uses.
    pub chat_model: ChatModel,
    /// How the source formatter indents.
    pub fmt_indent: FormatIndent,
    /// The column the formatter wraps text at, or `None` to leave lines unwrapped.
    pub fmt_wrap: Option<usize>,
    /// Whether inline elements get lines of their own.
    pub fmt_inline: FormatInline,
    /// Whether the source editor wraps long lines. Off: long lines scroll sideways.
    pub editor_wrap: bool,
    /// Whether typing `>` after an opening tag in markup adds the closing tag.
    pub editor_tag_close: TagClose,
}

impl Prefs {
    /// The formatter's options for these settings.
    pub fn format_options(&self) -> spine_format::Options {
        spine_format::Options {
            indent: self.fmt_indent.indent(),
            wrap: self.fmt_wrap,
            inline: self.fmt_inline.inline(),
        }
    }

    /// The file text: one `key=value` line per setting.
    pub fn to_text(&self) -> String {
        let theme = match self.theme {
            Theme::Dark => "dark",
            Theme::Light => "light",
        };
        let text = match self.text {
            TextSize::Small => "small",
            TextSize::Normal => "normal",
            TextSize::Large => "large",
        };
        let width = match self.width {
            Width::Narrow => "narrow",
            Width::Normal => "normal",
            Width::Wide => "wide",
        };
        let mcp = if self.mcp { "on" } else { "off" };
        let chat_model = self.chat_model.key();
        let wrap = self.fmt_wrap.map_or("off".to_string(), |w| w.to_string());
        let fmt_indent = self.fmt_indent.key();
        let fmt_inline = self.fmt_inline.key();
        let editor_wrap = if self.editor_wrap { "on" } else { "off" };
        let editor_tag_close = match self.editor_tag_close {
            TagClose::On => "on",
            TagClose::Off => "off",
        };
        format!(
            "theme={theme}\ntext={text}\nwidth={width}\nmcp={mcp}\nchat_model={chat_model}\n\
             fmt_indent={fmt_indent}\nfmt_wrap={wrap}\nfmt_inline={fmt_inline}\n\
             editor_wrap={editor_wrap}\neditor_tag_close={editor_tag_close}\n"
        )
    }

    /// Reads the file text. Blank lines and `#` comments are skipped, unknown keys
    /// and bad values are ignored, and anything missing keeps its default.
    pub fn from_text(text: &str) -> Prefs {
        let mut prefs = Prefs::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match (key.trim(), value.trim()) {
                ("theme", "dark") => prefs.theme = Theme::Dark,
                ("theme", "light") => prefs.theme = Theme::Light,
                ("text", "small") => prefs.text = TextSize::Small,
                ("text", "normal") => prefs.text = TextSize::Normal,
                ("text", "large") => prefs.text = TextSize::Large,
                ("width", "narrow") => prefs.width = Width::Narrow,
                ("width", "normal") => prefs.width = Width::Normal,
                ("width", "wide") => prefs.width = Width::Wide,
                ("mcp", "on") => prefs.mcp = true,
                ("mcp", "off") => prefs.mcp = false,
                ("chat_model", "default") => prefs.chat_model = ChatModel::Default,
                ("chat_model", "sonnet") => prefs.chat_model = ChatModel::Sonnet,
                ("chat_model", "opus") => prefs.chat_model = ChatModel::Opus,
                ("chat_model", "haiku") => prefs.chat_model = ChatModel::Haiku,
                ("fmt_indent", "2") => prefs.fmt_indent = FormatIndent::Spaces2,
                ("fmt_indent", "4") => prefs.fmt_indent = FormatIndent::Spaces4,
                ("fmt_indent", "8") => prefs.fmt_indent = FormatIndent::Spaces8,
                ("fmt_indent", "tab") => prefs.fmt_indent = FormatIndent::Tab,
                ("fmt_wrap", "off") => prefs.fmt_wrap = None,
                ("fmt_wrap", value) => {
                    if let Ok(width) = value.parse::<usize>() {
                        if (20..=400).contains(&width) {
                            prefs.fmt_wrap = Some(width);
                        }
                    }
                }
                ("fmt_inline", "flow") => prefs.fmt_inline = FormatInline::Flow,
                ("fmt_inline", "own") => prefs.fmt_inline = FormatInline::OwnLine,
                ("editor_wrap", "on") => prefs.editor_wrap = true,
                ("editor_wrap", "off") => prefs.editor_wrap = false,
                ("editor_tag_close", "on") => prefs.editor_tag_close = TagClose::On,
                ("editor_tag_close", "off") => prefs.editor_tag_close = TagClose::Off,
                _ => {}
            }
        }
        prefs
    }
}

const FILE_NAME: &str = "reader.txt";

/// Where the settings file lives. `SPINEWRITER_CONFIG_DIR` overrides the folder,
/// which is how tests keep away from the real settings.
pub fn config_file() -> Option<PathBuf> {
    Some(config_dir()?.join(FILE_NAME))
}

/// The folder SpineWriter keeps its settings and scripts in. `SPINEWRITER_CONFIG_DIR`
/// overrides it.
pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("SPINEWRITER_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(default_config_dir)
}

#[cfg(windows)]
fn default_config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("SpineWriter"))
}

#[cfg(target_os = "macos")]
fn default_config_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support/SpineWriter"))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn default_config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|dir| dir.join("spinewriter"))
}

fn load_from_disk() -> Prefs {
    config_file()
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|text| Prefs::from_text(&text))
        .unwrap_or_default()
}

fn store() -> &'static Mutex<Prefs> {
    static STORE: OnceLock<Mutex<Prefs>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(load_from_disk()))
}

/// The settings every reader window uses right now.
pub fn current() -> Prefs {
    *store().lock().unwrap_or_else(|e| e.into_inner())
}

/// Changes the settings, applies them to every reader window, and saves them.
/// A save that fails still applies for this run.
pub fn update(change: impl FnOnce(&mut Prefs)) {
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    change(&mut guard);
    let text = guard.to_text();
    drop(guard);
    let _ = save_text(&text);
}

fn save_text(text: &str) -> io::Result<()> {
    let Some(path) = config_file() else {
        return Ok(());
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip_through_the_file_text() {
        let prefs = Prefs {
            theme: Theme::Light,
            text: TextSize::Large,
            width: Width::Wide,
            mcp: true,
            chat_model: ChatModel::Opus,
            fmt_indent: FormatIndent::Tab,
            fmt_wrap: Some(100),
            fmt_inline: FormatInline::OwnLine,
            editor_wrap: true,
            editor_tag_close: TagClose::Off,
        };
        assert_eq!(Prefs::from_text(&prefs.to_text()), prefs);
        assert_eq!(Prefs::from_text(&Prefs::default().to_text()), Prefs::default());
    }

    #[test]
    fn missing_and_bad_values_fall_back_to_defaults() {
        assert_eq!(Prefs::from_text(""), Prefs::default());
        assert_eq!(Prefs::from_text("garbage without equals"), Prefs::default());
        let prefs = Prefs::from_text("theme=purple\ntext=large\nunknown=1\n");
        assert_eq!(prefs.theme, Theme::Dark);
        assert_eq!(prefs.text, TextSize::Large);
        assert_eq!(prefs.width, Width::Normal);
    }

    #[test]
    fn formatter_settings_have_defaults_and_bad_values_are_ignored() {
        let prefs = Prefs::from_text("fmt_indent=3\nfmt_wrap=5\nfmt_inline=maybe\n");
        assert_eq!(prefs.fmt_indent, FormatIndent::Spaces2);
        assert_eq!(prefs.fmt_wrap, None);
        assert_eq!(prefs.fmt_inline, FormatInline::Flow);
        let wrapped = Prefs::from_text("fmt_wrap=80\n");
        assert_eq!(wrapped.fmt_wrap, Some(80));
        assert_eq!(wrapped.format_options().wrap, Some(80));
    }

    #[test]
    fn editor_settings_default_to_no_wrap_and_tag_closing() {
        let prefs = Prefs::default();
        assert!(!prefs.editor_wrap);
        assert_eq!(prefs.editor_tag_close, TagClose::On);
        let prefs = Prefs::from_text("editor_wrap=on\neditor_tag_close=off\n");
        assert!(prefs.editor_wrap);
        assert_eq!(prefs.editor_tag_close, TagClose::Off);
    }

    #[test]
    fn comments_and_spacing_are_allowed() {
        let prefs = Prefs::from_text("# my settings\n  width = narrow  \n");
        assert_eq!(prefs.width, Width::Narrow);
        assert_eq!(prefs.theme, Theme::Dark);
    }
}
