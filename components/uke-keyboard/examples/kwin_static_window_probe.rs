use std::error::Error;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use uke_keyboard::static_laptop::StaticDesktop;
use uke_keyboard::wayland::KWinInput;
use wayland_client::Connection;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn pump(input: &Mutex<KWinInput>, connection: &Connection) -> Result<()> {
    input.lock().unwrap().dispatch_pending()?;
    if let Some(read) = connection.prepare_read() {
        let mut sockets = [PollFd::from_borrowed_fd(
            read.connection_fd(),
            PollFlags::IN,
        )];
        let timeout = Timespec {
            tv_sec: 0,
            tv_nsec: 30_000_000,
        };
        if poll(&mut sockets, Some(&timeout))? > 0 {
            read.read()?;
        }
    }
    input.lock().unwrap().dispatch_pending()?;
    Ok(())
}

fn until(
    input: &Mutex<KWinInput>,
    connection: &Connection,
    wait: Duration,
    mut ready: impl FnMut() -> bool,
) -> Result<bool> {
    let limit = Instant::now() + wait;
    while !ready() {
        if Instant::now() >= limit {
            return Ok(false);
        }
        pump(input, connection)?;
    }
    Ok(true)
}

fn main() -> Result<()> {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or("no runtime directory")?);
    if std::env::var_os("WAYLAND_SOCKET").is_none()
        || std::env::var("UKE_STATIC_WINDOWS_PROBE").as_deref() != Ok("1")
        || !runtime.join(".uke-static-windows-fixture").is_file()
    {
        return Err("launch as the input method in the private KWin fixture".into());
    }

    let connection = Connection::connect_to_env()?;
    let input = Mutex::new(KWinInput::attach(&connection)?);
    input.lock().unwrap().flush()?;
    eprintln!("UKE_WINDOWS_READY");
    let wait = Duration::from_secs(10);
    let scenario = std::env::var("UKE_STATIC_DESKTOP_SCENARIO")?;
    let mut desktop = StaticDesktop::default();
    for cycle in 1..=if scenario == "full" { 2 } else { 1 } {
        if !until(&input, &connection, wait, || {
            runtime.join(format!("start-{cycle}")).is_file()
        })? {
            return Err("missing route start command".into());
        }
        desktop.start(&input, "Virtual-0", Instant::now())?;
        if !until(&input, &connection, wait, || {
            desktop.advance(&input, scenario != "cancelled", Instant::now());
            desktop.tablet_output().is_some() || desktop.idle()
        })? {
            return Err("the static desktop did not respond".into());
        }

        if scenario != "full" {
            if !desktop.idle() {
                return Err("cancelled or refused attempt became active".into());
            }
            match (scenario.as_str(), desktop.take_error()) {
                ("refused", Some(error))
                    if error.contains("declined the static pointer boundary") =>
                {
                    ()
                }
                ("cancelled", None) => (),
                (_, error) => return Err(format!("unexpected desktop result {error:?}").into()),
            }
            eprintln!("UKE_WINDOWS_ROLLBACK {scenario}");
            break;
        }
        if desktop.tablet_output() != Some("Virtual-0") {
            return Err(format!(
                "the static desktop did not activate: {:?}",
                desktop.take_error()
            )
            .into());
        }
        eprintln!("UKE_WINDOWS_STARTED {cycle}");

        if !until(&input, &connection, wait, || {
            runtime.join(format!("stop-{cycle}")).is_file()
        })? {
            return Err("missing route stop command".into());
        }
        if !until(&input, &connection, wait, || {
            desktop.advance(&input, false, Instant::now());
            desktop.idle()
        })? {
            return Err("the static desktop did not restore".into());
        }
        if let Some(error) = desktop.take_error() {
            return Err(error.into());
        }
        eprintln!("UKE_WINDOWS_RESTORING {cycle}");
    }
    if !until(&input, &connection, wait, || runtime.join("done").is_file())? {
        return Err("fixture did not confirm restored windows".into());
    }
    eprintln!("UKE_WINDOWS_COMPLETE");
    Ok(())
}
