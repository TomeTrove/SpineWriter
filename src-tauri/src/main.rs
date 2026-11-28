// Always use the GUI subsystem on Windows so no console window opens, including in
// debug builds. DO NOT REMOVE!!
#![windows_subsystem = "windows"]

fn main() {
    spinewriter_lib::run()
}
