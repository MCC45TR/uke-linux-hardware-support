use std::error::Error;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use wayland_client::globals::GlobalListContents;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, globals};

mod protocol {
    use wayland_client;

    mod __interfaces {
        use wayland_client::backend as wayland_backend;
        wayland_scanner::generate_interfaces!("protocols/fake-input.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/fake-input.xml");
}

use protocol::org_kde_kwin_fake_input::OrgKdeKwinFakeInput;

struct Fixture;

impl Dispatch<WlRegistry, GlobalListContents> for Fixture {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Fixture: ignore OrgKdeKwinFakeInput);

fn main() -> Result<(), Box<dyn Error>> {
    const SOCKET: &str = "uke-setup-proof";
    const LEFT_BUTTON: u32 = 0x110;
    let runtime: PathBuf = std::env::var_os("XDG_RUNTIME_DIR")
        .ok_or("missing isolated runtime directory")?
        .into();
    if std::env::var("UKE_KWIN_ISOLATED_INPUT").as_deref() != Ok("1")
        || std::env::var("WAYLAND_DISPLAY").as_deref() != Ok(SOCKET)
        || !runtime.is_absolute()
        || runtime.file_name().and_then(|name| name.to_str()) != Some("runtime")
    {
        return Err("run this input fixture through the isolated KWin test".into());
    }

    let args: Vec<_> = std::env::args().skip(1).collect();
    let (kind, x, y, target) = match args.as_slice() {
        [kind, x, y] if matches!(kind.as_str(), "touch" | "mouse" | "hold") => (kind, x, y, None),
        [kind, x, y, end_x, end_y]
            if matches!(
                kind.as_str(),
                "drag"
                    | "touch-drag"
                    | "chord"
                    | "scroll"
                    | "pinch"
                    | "swipe-3"
                    | "swipe-4"
                    | "burst"
                    | "stress"
            ) =>
        {
            (kind, x, y, Some((end_x, end_y)))
        }
        _ => {
            return Err("expected an input action and its start or end coordinates".into());
        }
    };
    let x = f64::from(x.parse::<u16>()?);
    let y = f64::from(y.parse::<u16>()?);
    let contacts = match kind.as_str() {
        "mouse" | "drag" | "burst" | "stress" => 0,
        "scroll" | "pinch" => 2,
        "swipe-3" => 3,
        "swipe-4" => 4,
        _ => 1,
    };
    let touch = contacts > 0;

    let connection = Connection::from_socket(UnixStream::connect(runtime.join(SOCKET))?)?;
    let (globals, mut queue) = globals::registry_queue_init::<Fixture>(&connection)?;
    let input: OrgKdeKwinFakeInput = globals.bind(&queue.handle(), 3..=3, ())?;
    let mut fixture = Fixture;
    input.authenticate(
        "Uke Keyboard acceptance fixture".into(),
        "Pointer and touch checks in an isolated KWin compositor".into(),
    );
    if matches!(kind.as_str(), "burst" | "stress")
        && let Some((cross_x, cross_y)) = target
    {
        if !runtime.join(".uke-static-pointer-fixture").is_file() {
            return Err("run rapid pointer events only in the static pointer fixture".into());
        }
        let cross_x = f64::from(cross_x.parse::<u16>()?);
        let cross_y = f64::from(cross_y.parse::<u16>()?);
        queue.roundtrip(&mut fixture)?;
        std::thread::sleep(Duration::from_millis(150));
        for index in 0..if kind == "burst" { 1 } else { 64 } {
            input.pointer_motion_absolute(x, y);
            input.pointer_motion_absolute(cross_x, cross_y + f64::from(index % 12));
            input.button(LEFT_BUTTON, 1);
            input.button(LEFT_BUTTON, 0);
        }
        queue.roundtrip(&mut fixture)?;
        // Keep the emulated seat present until the receiving client sees the release.
        std::thread::sleep(Duration::from_millis(120));
        return Ok(());
    }
    if !touch {
        input.pointer_motion_absolute(x, y);
    }
    queue.roundtrip(&mut fixture)?;
    // The receiving Qt clients bind their new seat devices on other connections.
    std::thread::sleep(Duration::from_millis(150));
    if touch {
        for id in 0..contacts {
            input.touch_down(id, x + f64::from(id) * 18.0, y);
        }
        input.touch_frame();
    } else {
        input.button(LEFT_BUTTON, 1);
    }
    queue.roundtrip(&mut fixture)?;
    if let Some((end_x, end_y)) = target {
        let end_x = f64::from(end_x.parse::<u16>()?);
        let end_y = f64::from(end_y.parse::<u16>()?);
        if kind == "chord" {
            std::thread::sleep(Duration::from_millis(75));
            input.touch_down(1, end_x, end_y);
            input.touch_frame();
            queue.roundtrip(&mut fixture)?;
            std::thread::sleep(Duration::from_millis(70));
            input.touch_up(1);
            input.touch_frame();
            queue.roundtrip(&mut fixture)?;
        } else {
            for step in 1..=8 {
                let fraction = f64::from(step) / 8.0;
                let intermediate_x = x + (end_x - x) * fraction;
                let intermediate_y = y + (end_y - y) * fraction;
                if touch {
                    for id in 0..contacts {
                        let point_x = if kind == "pinch" && id == 1 {
                            2.0 * x - intermediate_x + 18.0
                        } else {
                            intermediate_x + f64::from(id) * 18.0
                        };
                        input.touch_motion(id, point_x, intermediate_y);
                    }
                    input.touch_frame();
                } else {
                    input.pointer_motion_absolute(intermediate_x, intermediate_y);
                }
                queue.roundtrip(&mut fixture)?;
                std::thread::sleep(Duration::from_millis(35));
            }
        }
    }
    let hold_ms = if kind == "hold" { 750 } else { 100 };
    std::thread::sleep(Duration::from_millis(hold_ms));
    if touch {
        for id in 0..contacts {
            input.touch_up(id);
        }
        input.touch_frame();
    } else {
        input.button(LEFT_BUTTON, 0);
    }
    queue.roundtrip(&mut fixture)?;
    Ok(())
}
