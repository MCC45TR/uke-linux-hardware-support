use std::error::Error;

use uke_keyboard::wayland::KWinInput;
use wayland_client::Connection;

fn main() -> Result<(), Box<dyn Error>> {
    if std::env::var_os("WAYLAND_SOCKET").is_none() {
        return Err("launch this probe through an isolated KWin input-method session".into());
    }
    let mut input = KWinInput::attach(&Connection::connect_to_env()?)?;

    loop {
        input.blocking_dispatch()?;
        if let Some(focus) = input.current_focus()
            && input.commit_text(focus, "ğ")?
        {
            input.flush()?;
            // KWin forwards the provider's standard error.
            eprintln!("UKE_KWIN_WIRE_COMMIT_SENT");
            break;
        }
    }

    // The isolated compositor owns this process and disconnects it on exit.
    loop {
        input.blocking_dispatch()?;
    }
}
