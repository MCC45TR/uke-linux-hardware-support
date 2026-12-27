use std::path::Path;
use std::process::ExitCode;

use uke_keyboard::{APPLICATION_VERSION, run_panel, toggle_desktop, toggle_floating};

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    if let Some(argument) = arguments.next() {
        if arguments.next().is_none() {
            if argument == "--check-panel-renderer" {
                return match uke_keyboard::check_panel_renderer() {
                    Ok(()) => {
                        println!("Uke DMA-BUF: two 3200x2136 targets, orientation, colors and touch mapping verified");
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("Uke DMA-BUF check: {error}");
                        ExitCode::FAILURE
                    }
                };
            }
            if argument == "--version" {
                println!("uke-plasma-keyboard-rs {}", APPLICATION_VERSION.trim());
                return ExitCode::SUCCESS;
            }
            if argument == "--float" || argument == "--desktop" {
                let toggle = if argument == "--float" {
                    toggle_floating
                } else {
                    toggle_desktop
                };
                return match toggle() {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("Uke Plasma Keyboard: {error}");
                        ExitCode::FAILURE
                    }
                };
            }
        }
        eprintln!("Usage: uke-plasma-keyboard-rs [--version | --float | --desktop | --check-panel-renderer]");
        return ExitCode::from(2);
    }
    if std::env::var_os("WAYLAND_SOCKET").is_none() {
        eprintln!("Select Uke Plasma Keyboard in Plasma's Virtual Keyboard settings.");
        return ExitCode::FAILURE;
    }

    // Limit allocator arenas in this process before Qt creates its worker
    // threads. With transparent huge pages each sparse arena can keep an
    // entire large page resident after the keyboard is dismissed.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
    // These are process-local settings applied before Qt starts any threads.
    let style_modules = Path::new("/usr/share/uke-plasma-keyboard-rs/plasma-style");
    let existing_imports = std::env::var_os("QML_IMPORT_PATH").unwrap_or_default();
    if let Ok(imports) = std::env::join_paths(
        std::iter::once(style_modules.to_path_buf()).chain(std::env::split_paths(&existing_imports)),
    ) {
        unsafe { std::env::set_var("QML_IMPORT_PATH", imports) };
    }
    unsafe {
        // Render-control panels have no window frame clock to flush a deferred
        // touch move. Deliver each sample to the gesture recognizer even when
        // the touchpad itself has no visual change to repaint.
        if Path::new("/sys/class/misc/uke-keyboard-panel/role").exists() {
            std::env::set_var("QML_NO_TOUCH_COMPRESSION", "1");
        }
        std::env::set_var("QT_IM_MODULE", "qtvirtualkeyboard");
        std::env::set_var("QT_WAYLAND_USE_BYPASSWINDOWMANAGERHINT", "1");
        // Select the installed style before constructing the first InputPanel.
        std::env::set_var("QT_VIRTUALKEYBOARD_STYLE", "Breeze");
        std::env::set_var(
            "QT_VIRTUALKEYBOARD_LAYOUT_PATH",
            "/usr/share/uke-plasma-keyboard-rs/layouts",
        );
    }

    let panel = Path::new("/usr/share/uke-plasma-keyboard-rs/KeyboardPanel.qml");
    match run_panel(panel) {
        Ok(status) => ExitCode::from(u8::try_from(status).unwrap_or(1)),
        Err(error) => {
            eprintln!("Uke Plasma Keyboard: {error}");
            ExitCode::FAILURE
        }
    }
}
