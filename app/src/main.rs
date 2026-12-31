#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    if let Err(error) = glide_ui::run() {
        glide_windows::show_error(&error.to_string());
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Plexa Glide requires Windows 11. Run cargo test to verify the portable detector.");
}
