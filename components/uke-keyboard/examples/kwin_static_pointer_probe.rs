use std::error::Error;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::time::Duration;

use uke_keyboard::static_laptop::PointerBoundary;

fn main() -> Result<(), Box<dyn Error>> {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or("no runtime directory")?);
    if std::env::var_os("WAYLAND_SOCKET").is_none()
        || std::env::var("UKE_STATIC_POINTER_TEST").as_deref() != Ok("1")
        || !runtime.join(".uke-static-pointer-fixture").is_file()
    {
        return Err("run as the input method of the private KWin fixture".into());
    }

    let socket = UnixListener::bind(runtime.join("static-pointer-probe"))?;
    let mut boundary = None::<PointerBoundary>;
    for stream in socket.incoming() {
        let mut stream = stream?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut request = String::new();
        BufReader::new(&stream).read_line(&mut request)?;
        let mut arguments = request.split_whitespace();
        let response = match (
            arguments.next(),
            arguments.next(),
            arguments.next(),
            arguments.next(),
        ) {
            (Some("acquire"), Some(tablet), Some(external), None) if boundary.is_none() => {
                match PointerBoundary::acquire(tablet, external) {
                    Ok(active) => {
                        boundary = Some(active);
                        "acquired".into()
                    }
                    Err(error) => format!("declined {error}"),
                }
            }
            (Some("receive"), None, None, None) => {
                if boundary.as_mut().is_some_and(PointerBoundary::receive) {
                    "active".into()
                } else {
                    boundary = None;
                    "revoked".into()
                }
            }
            (Some("release"), None, None, None) => {
                let released = boundary
                    .take()
                    .is_some_and(|lease| lease.release().unwrap_or(false));
                if released { "released" } else { "missing" }.into()
            }
            (Some("exit"), None, None, None) => std::process::exit(0),
            _ => "invalid fixture command".into(),
        };
        writeln!(stream, "{response}")?;
    }
    Ok(())
}
