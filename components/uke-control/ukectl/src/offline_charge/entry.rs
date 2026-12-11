// SPDX-License-Identifier: MIT

use std::ffi::OsString;
use std::io::{self, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::drm::offline::OfflineDisplay;
use crate::offline_boot::{self, Mode};
use crate::process;
use crate::service_event::SignalMask;

use super::input::{Input, Termination};
use super::policy::{ChargingSession, KeyEvent};
use super::sampler::{self, Sampler};
use super::screen::Screen;
use super::Snapshot;

#[derive(Debug, Eq, PartialEq)]
enum Request { Status, Run }

fn parse(mut arguments: impl Iterator<Item = OsString>) -> Option<Request> {
    let argument = arguments.next()?;
    if arguments.next().is_some() { return None; }
    match argument.to_str()? {
        "--status" => Some(Request::Status),
        "--run" => Some(Request::Run),
        _ => None,
    }
}

fn power_action(action: &'static str, failure: &'static str) -> io::Result<()> {
    let changed = Command::new("/usr/bin/systemctl").arg0("systemctl").args(["--no-block", action])
        .status().is_ok_and(|status| status.success());
    if !changed {
        return Err(io::Error::other(failure));
    }
    Ok(())
}

fn wait(waiters: &mut [libc::pollfd], timeout: libc::c_int) -> io::Result<()> {
    if unsafe { libc::poll(waiters.as_mut_ptr(), waiters.len() as libc::nfds_t, timeout) } < 0
        && io::Error::last_os_error().raw_os_error() != Some(libc::EINTR)
    {
        return Err(io::Error::other("power_key_poll_failed"));
    }
    Ok(())
}

fn charge_screen() -> io::Result<()> {
    super::locale::initialize();
    let _mask = SignalMask::block_termination()?;
    let termination = Termination::open()?;
    if Path::new("/run/plymouth/pid").exists() {
        let mut quit = Command::new("/usr/bin/plymouth");
        quit.args(["quit", "--retain-splash"]);
        process::report(&mut quit, Duration::from_secs(2), 4096);
    }
    run_session(Path::new("/"), &termination, power_action)
}

fn run_session(
    root: &Path,
    termination: &Termination,
    mut power: impl FnMut(&'static str, &'static str) -> io::Result<()>,
) -> io::Result<()> {
    let dimensions = (Screen::WIDTH as usize, Screen::HEIGHT as usize);
    let sys = root.join("sys");
    let dri = root.join("dev/dri");
    let input = root.join("dev/input");
    let now = Instant::now();
    let readiness = now + Duration::from_secs(30);
    let mut next_display_probe = Some(now);
    let mut next_input_probe = Some(now);
    let mut display = None::<(OfflineDisplay, Screen)>;
    let mut keys = Vec::<Input>::new();
    let mut session = ChargingSession::new();
    let mut sampler = Sampler::new(now);
    let mut detail_sampler = Sampler::new(now);
    let mut snapshot = Snapshot::default();
    let mut details = Snapshot::default();
    let mut rendered = snapshot.clone();
    let mut prior = String::new();
    let mut output = io::stdout().lock();
    writeln!(output, "Offline charging active; firmware retains all charging control.")?;
    output.flush()?;
    while !termination.pending() {
        let now = Instant::now();
        for key in &mut keys {
            let source = key.index;
            key.drain(|event| {
                if session.key_event(source, event, now) {
                    if let Some((display, screen)) = &mut display {
                        if rendered != snapshot {
                            screen.render(&snapshot);
                            if display.show(&screen.pixels, dimensions.0, dimensions.1).is_ok() {
                                rendered = snapshot.clone();
                            }
                        }
                        if display.blank(false) { session.blanked(false); }
                    }
                }
            });
        }
        if session.boot_requested(now) {
            if let Some((display, _)) = &display { display.blank(false); }
            return power("reboot", "normal_boot_request_failed");
        }
        if let Some(sample) = sampler.update(now, || sampler::sample(&sys)) {
            if session.poweroff_requested(&sample, now) {
                return power("poweroff", "poweroff_request_failed");
            }
            let capacity = if sample.valid { sample.percent.to_string() } else { "unknown".into() };
            let state = format!("{capacity}/{}/{}", String::from_utf8_lossy(&sample.status), String::from_utf8_lossy(&sample.health));
            if state != prior {
                writeln!(output, "Battery {state}")?;
                output.flush()?;
                prior = state;
            }
            snapshot = sample;
        }
        let visible = display.is_some() && !session.is_blank();
        let stamp = snapshot.stamp;
        if let Some(detail) = detail_sampler.update_when(now, visible && snapshot.online, || sampler::details(&sys, stamp)) {
            details = detail;
        }
        snapshot.source = None;
        snapshot.limits = Default::default();
        if visible && snapshot.online && details.stamp == stamp {
            snapshot.source = details.source;
            snapshot.limits = details.limits;
        }
        if visible && rendered != snapshot {
            if let Some((panel, screen)) = &mut display {
                screen.render(&snapshot);
                match panel.show(&screen.pixels, dimensions.0, dimensions.1) {
                    Ok(()) => rendered = snapshot.clone(),
                    Err(error) => {
                        eprintln!("Offline charging display stopped: {error}");
                        display = None;
                    }
                }
            }
        }
        if next_display_probe.is_some_and(|next| now >= next.min(readiness)) {
            if now >= readiness {
                next_display_probe = None;
                eprintln!("Offline charging display unavailable; power monitoring remains active.");
            } else {
                next_display_probe = Some(now + Duration::from_millis(250));
                if let Ok(Some(mut panel)) = OfflineDisplay::open(&dri, dimensions) {
                    let mut screen = Screen::new();
                    screen.render(&snapshot);
                    if panel.show(&screen.pixels, dimensions.0, dimensions.1).is_ok() {
                        rendered = snapshot.clone();
                        session.screen_ready(Instant::now());
                        display = Some((panel, screen));
                        next_display_probe = None;
                    }
                }
            }
        }
        if next_input_probe.is_some_and(|next| now >= next.min(readiness)) {
            if now >= readiness {
                next_input_probe = None;
                eprintln!("Offline charging key discovery ended; unplug shutdown remains active.");
            } else {
                let discovered = Input::discover(&input, &keys);
                keys.extend(discovered);
                let complete = keys.iter().any(|key| key.accepts_power) && keys.iter().any(|key| key.accepts_volume);
                next_input_probe = (!complete).then_some(now + Duration::from_secs(1));
            }
        }
        if let Some((display, _)) = &display {
            if session.should_blank(now) {
                session.blanked(display.blank(true));
                details = Snapshot::default();
            }
        } else {
            session.should_blank(now);
        }
        let mut waiters: Vec<_> = keys.iter().map(Input::waiter).collect();
        waiters.push(termination.waiter());
        for fd in [sampler.descriptor(), detail_sampler.descriptor()].into_iter().flatten() {
            waiters.push(libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        }
        let now = Instant::now();
        let mut timeout = session.poll_timeout_ms(now);
        for next in [next_display_probe, next_input_probe].into_iter().flatten() {
            let remaining = next.min(readiness).saturating_duration_since(now);
            timeout = timeout.min(remaining.as_nanos().div_ceil(1_000_000) as i32);
        }
        wait(&mut waiters, timeout)?;
        for (index, waiter) in waiters[..keys.len()].iter().enumerate().rev() {
            if waiter.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                let source = keys.remove(index).index;
                session.key_event(source, KeyEvent::EventsDropped, Instant::now());
                if Instant::now() < readiness {
                    next_input_probe = Some(Instant::now());
                }
            }
        }
    }
    if let Some((display, _)) = &display { display.blank(false); }
    Ok(())
}

fn execute(request: Request) -> io::Result<()> {
    let mode = offline_boot::mode(Path::new("/")).map_err(io::Error::other)?;
    if request == Request::Status {
        let mut output = io::stdout().lock();
        return writeln!(output, "{{\"schema_version\":1,\"kind\":\"uke_offline_charge_boot\",\"charger_boot\":{},\"conflicting_signal\":{},\"firmware_set_performed\":false,\"physical_offline_charging_qualified\":false}}",
            mode == Mode::Charger, mode == Mode::Invalid);
    }
    if unsafe { libc::geteuid() } != 0 || mode != Mode::Charger || !Path::new("/run/uke-offline-charge").exists() {
        return Err(io::Error::other("charger_boot_required"));
    }
    charge_screen()
}

pub fn run() -> u8 {
    let Some(request) = parse(std::env::args_os().skip(1)) else {
        eprintln!("Usage: uke-offline-charge --status | --run");
        return 2;
    };
    if let Err(error) = execute(request) {
        eprintln!("Offline charging UI: {error}");
        69
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shuts_down_after_verified_unplug_with_no_display_or_input_devices() {
        use crate::battery_model::checkpoint::tests::Scratch;
        use std::fs;
        use std::os::unix::fs::symlink;

        let scratch = Scratch::new();
        let sys = scratch.0.join("sys");
        let driver = sys.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
        let provider = sys.join("devices/power");
        let battery = sys.join("class/power_supply/qcom-battmgr-bat");
        let usb = sys.join("class/power_supply/qcom-battmgr-usb");
        for path in [&driver, &provider, &battery, &usb] { fs::create_dir_all(path).unwrap(); }
        symlink(driver, provider.join("driver")).unwrap();
        symlink(&provider, battery.join("device")).unwrap();
        symlink(&provider, usb.join("device")).unwrap();
        fs::write(provider.join("uke_battmgr_state"), b"1 1 2 3 1 0 0 0 0 0 1 4\n").unwrap();
        fs::write(usb.join("online"), b"0\n").unwrap();

        let _mask = SignalMask::block_termination().unwrap();
        let termination = Termination::open().unwrap();
        let began = Instant::now();
        let mut actions = Vec::new();
        run_session(&scratch.0, &termination, |action, _| { actions.push(action); Ok(()) }).unwrap();
        assert_eq!(actions, ["poweroff"]);
        assert!(began.elapsed() >= Duration::from_secs(3));
        assert!(began.elapsed() < Duration::from_secs(15));
    }

    #[test]
    fn requires_the_existing_single_offline_charge_operation() {
        let parse = |arguments: &[&str]| parse(arguments.iter().copied().map(OsString::from));
        assert_eq!(parse(&["--status"]), Some(Request::Status));
        assert_eq!(parse(&["--run"]), Some(Request::Run));
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&["--run", "--status"]), None);
        assert_eq!(parse(&["--reboot"]), None);
    }
}
