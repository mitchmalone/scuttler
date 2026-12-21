// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Icon extraction runs in a throwaway child process so AppKit's icon cache dies with
    // it instead of living in the app (see src/icons.rs).
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--extract-icons") {
        if let Some(dir) = args.get(2) {
            scuttler_lib::extract_icons_cli(std::path::Path::new(dir));
        }
        return;
    }

    scuttler_lib::run()
}
