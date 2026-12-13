use std::error::Error;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let layout = std::env::var_os("UKE_KWIN_PANEL_QML").ok_or("missing Qt panel fixture")?;
    // This is before starting Qt or any other thread in the probe.
    unsafe {
        std::env::set_var("QT_WAYLAND_USE_BYPASSWINDOWMANAGERHINT", "1");
        if std::env::var_os("UKE_TEST_VIRTUAL_KEYBOARD").is_some() {
            std::env::set_var("QT_IM_MODULE", "qtvirtualkeyboard");
            std::env::remove_var("QT_VIRTUALKEYBOARD_STYLE");
            if std::env::var_os("QT_VIRTUALKEYBOARD_LAYOUT_PATH").is_none() {
                std::env::set_var(
                    "QT_VIRTUALKEYBOARD_LAYOUT_PATH",
                    "/usr/share/plasma/keyboard/layouts",
                );
            }
        }
    }
    let result = uke_keyboard::run_panel(&PathBuf::from(layout))?;
    std::process::exit(result);
}
