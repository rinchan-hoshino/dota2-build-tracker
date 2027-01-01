#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::io::Write;

fn main() {
    if std::env::args().any(|arg| arg == "--self-test") {
        #[cfg(windows)]
        {
            match dbt::platform::self_test::run_windows_self_test() {
                Ok(detail) => {
                    println!("{detail}");
                    println!("DBT_SELF_TEST_OK {}", dbt::core::updater::CURRENT_VERSION);
                    let _ = std::io::stdout().flush();
                    std::process::exit(0);
                }
                Err(err) => {
                    eprintln!("DBT_SELF_TEST_FAIL: {err}");
                    let _ = std::io::stderr().flush();
                    std::process::exit(1);
                }
            }
        }
        #[cfg(not(windows))]
        {
            println!("DBT_SELF_TEST_OK {}", dbt::core::updater::CURRENT_VERSION);
            let _ = std::io::stdout().flush();
            std::process::exit(0);
        }
    }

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
