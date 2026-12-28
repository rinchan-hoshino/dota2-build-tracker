#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    {
        if let Err(e) = fulcrum::platform::app::run_app() {
            eprintln!("Fulcrum error: {e}");
            std::process::exit(1);
        }
    }

    #[cfg(not(windows))]
    {
        println!("Fulcrum desktop UI targets Windows (Direct2D/DirectWrite). Run `cargo test` to verify core engine on macOS/Linux.");
    }
}
