//! Platform application entry point — delegates Window 2 to the GPUI 0.3.0 Forged Bronze shell.

pub fn run_app() -> Result<(), String> {
    crate::platform::gpui_app::run_app()
}
