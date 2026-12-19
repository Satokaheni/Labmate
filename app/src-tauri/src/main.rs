// Hides the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Before anything else starts: this changes the PATH the rest of the app inherits.
    labmate_app::env_path::fix();
    labmate_app::run()
}
