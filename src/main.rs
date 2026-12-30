#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    {
        if let Err(e) = dbt::platform::app::run_app() {
            eprintln!("DBT error: {e}");
            std::process::exit(1);
        }
    }

    #[cfg(not(windows))]
    {
        println!("Dota 2 Build Tracker (DBT) desktop UI targets Windows (Direct2D/DirectWrite). Run `cargo test` to verify core engine on macOS/Linux.");
    }
}
