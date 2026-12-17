// Embeds the SpineWriter icon in the Windows executable, so Explorer, the taskbar and Alt-Tab show it.
// Also embeds the contributors' avatars from `avatars/`, written at release time by
// scripts/contributors.sh. A missing folder means no avatars, so a fresh clone still builds.
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=../../assets/dist/icon.ico");
    println!("cargo:rerun-if-changed=avatars");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/dist/icon.ico");
        res.set("ProductName", "SpineWriter");
        res.set("FileDescription", "SpineWriter");
        res.compile().expect("failed to embed the application icon");
    }

    write_avatars();
}

/// Writes `$OUT_DIR/avatars.rs`: a static table of `(login, bytes)` for every file in
/// `avatars/` whose name is a plausible GitHub login.
fn write_avatars() {
    let dir = Path::new("avatars");
    let mut entries: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let stem = path.file_stem()?.to_str()?.to_string();
            let is_login = !stem.is_empty()
                && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            (path.is_file() && is_login && path.extension().is_some_and(|e| e == "img"))
                .then(|| (stem, path))
        })
        .collect();
    entries.sort();

    let mut code = String::from("pub static AVATARS: &[(&str, &[u8])] = &[\n");
    for (login, path) in &entries {
        let abs = std::fs::canonicalize(path).expect("avatar path is readable").display().to_string();
        // Windows canonical paths carry a `\\?\` prefix that include_bytes! should not see.
        let abs = abs.strip_prefix(r"\\?\").unwrap_or(&abs);
        // {:?} escapes Windows backslashes inside the generated string literal.
        let _ = writeln!(code, "    ({login:?}, include_bytes!({abs:?})),");
    }
    code.push_str("];\n");

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    std::fs::write(out.join("avatars.rs"), code).expect("write avatars.rs");
}
