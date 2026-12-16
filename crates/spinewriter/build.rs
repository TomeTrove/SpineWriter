// Embeds the SpineWriter icon in the Windows executable, so Explorer, the taskbar and Alt-Tab show it.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/dist/icon.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/dist/icon.ico");
        res.set("ProductName", "SpineWriter");
        res.set("FileDescription", "SpineWriter");
        res.compile().expect("failed to embed the application icon");
    }
}
