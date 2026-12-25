// No console window behind the browser in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    arcade_browser_lib::run()
}
