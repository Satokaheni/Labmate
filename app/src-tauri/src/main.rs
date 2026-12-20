// Hides the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The clock starts first: `fix` may wait for the login shell, and that is part of the launch.
    labmate_app::meter::mark_process_start();
    // Before anything else starts: this changes the PATH the rest of the app inherits.
    labmate_app::env_path::fix();
    labmate_app::meter::mark_env_fixed();
    labmate_app::run()
}
