#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    {
        if let Err(e) = dotabp::platform::app::run_app() {
            eprintln!("DotaBP error: {e}");
            std::process::exit(1);
        }
    }

    #[cfg(not(windows))]
    {
        println!("DotaBP desktop UI targets Windows (Direct2D/DirectWrite). Run `cargo test` to verify core engine on macOS/Linux.");
    }
}
