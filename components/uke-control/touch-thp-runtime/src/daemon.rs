// SPDX-License-Identifier: GPL-3.0-or-later
// Legacy userspace fallback with the retained O82 admission and event ordering.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::time::{Duration, Instant};

use super::events::{self, PowerMonitor, Stop};
use super::firmware::{self, Image};
use super::geometry::{self, Geometry};
use super::gpio::{Controller, Interrupt};
use super::input::Slot;
use super::packet::{self, Frame, Watchdog, FRAME_SIZE};
use super::panel::{self, Guard, Outcome, Panel, Recovery, RecoveryOps, State, TransferError, WatchdogFault};
use super::power::{self, Mode};
use super::spi::{Device, Transport};
use super::uapi::exact_cells;
use super::uinput::Input;

const SPI_BUS: &str = "/sys/bus/spi/devices";
const GPIO_BUS: &str = "/sys/bus/gpio/devices";
const DSI_BUS: &str = "/sys/bus/mipi-dsi/devices";
const BOARD: &str = "/sys/firmware/devicetree/base/compatible";
const BUFFER: &str = "/sys/module/spidev/parameters/bufsiz";
const SUPPLY: &str = "/sys/class/power_supply/qcom-battmgr-usb/online";
const CONTACT_TIMEOUT: Duration = Duration::from_millis(100);
const LAB_LIMIT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Operation { Daemon, LiveLab, ProbeRates }

fn operation(args: &[OsString]) -> io::Result<Operation> {
    if let [arg] = args {
        return match arg.to_str() {
            Some("--daemon") => Ok(Operation::Daemon),
            Some("--live-lab") => Ok(Operation::LiveLab),
            Some("--probe-game-rates") => Ok(Operation::ProbeRates),
            _ => Err(usage()),
        };
    }
    Err(usage())
}

fn usage() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Usage: uke-touch-thp --daemon | --live-lab | --probe-game-rates",
    )
}

fn transfer_error(error: TransferError) -> io::Error {
    match error {
        TransferError::Io(error) => error,
        error @ TransferError::Changed => io::Error::other(error),
    }
}

fn lab_admission() -> io::Result<()> {
    let mut admission = Vec::new();
    File::open("/run/uke-touch-csot-admitted")?.take(128).read_to_end(&mut admission)?;
    let token = admission.split(|&byte| byte == b'\n').next().unwrap_or_default();
    if token != b"uke-gpio26-input-high-cascade" {
        return Err(io::Error::other("Touch supplier preflight missing"));
    }
    Ok(())
}

fn wait_for_panel(stop: &Stop, operation: Operation) -> io::Result<Option<(Panel, State)>> {
    let mut panel = None;
    for _ in 0..100 {
        if let Some(path) = panel::find_provider(Path::new(DSI_BUS))? {
            panel = Some(Panel::open(&path)?);
            break;
        }
        if events::wait(stop.fd(), None, None, None, Some(Duration::from_millis(100)))?.stop {
            return Ok(None);
        }
    }
    let panel = panel.ok_or_else(|| io::Error::other("O82 kernel panel-reset provider is unavailable"))?;
    let mut state = panel.state()?;
    if !state.ready {
        if operation == Operation::ProbeRates {
            return Err(io::Error::other("O82 kernel panel-reset provider is not ready"));
        }
        events::notify(c"READY=1\nSTATUS=Waiting for active panel; no touch input device")?;
        println!("Waiting for active O82 panel before touch initialization");
        while !state.ready {
            let ready = events::wait(stop.fd(), None, Some(panel.file().as_raw_fd()), None, None)?;
            if ready.stop {
                return Ok(None);
            }
            state = panel.state()?;
        }
    }
    Ok(Some((panel, state)))
}

pub trait Contacts {
    fn reset_from(&mut self, reference: &Frame);
    fn process(&mut self, frame: &Frame) -> &[Slot];
}

struct StateMachine<'a, Core> {
    input: Input,
    interrupt: Interrupt,
    transport: Transport,
    core: Core,
    reference: &'a Frame,
    image: Option<&'a Image>,
    mode: Mode,
    watchdog: Watchdog,
    contacts: usize,
}

impl<Core: Contacts> RecoveryOps for StateMachine<'_, Core> {
    fn release_contacts(&mut self) -> io::Result<()> {
        self.input.publish(&[])?;
        self.contacts = 0;
        Ok(())
    }

    fn reset_tracker(&mut self) {
        self.core.reset_from(self.reference);
        self.watchdog = Watchdog::default();
    }

    fn drain_interrupts(&mut self) -> io::Result<()> {
        self.interrupt.drain()
    }

    fn reload(&mut self, guard: &Guard<'_>, idle: bool) -> Result<(), TransferError> {
        let image = self.image.ok_or_else(|| io::Error::other("Missing pinned normal firmware"))?;
        firmware::start(&mut self.transport, guard, image, idle)?;
        self.mode.reloaded();
        Ok(())
    }
}

#[derive(Default)]
struct Counts {
    valid: u64,
    rejected: u64,
    contact_frames: u64,
    coalesced_edges: u64,
}

fn earliest(first: Option<Duration>, second: Option<Duration>) -> Option<Duration> {
    match (first, second) {
        (Some(first), Some(second)) => Some(first.min(second)),
        (first, second) => first.or(second),
    }
}

fn run<Core: Contacts>(
    mut machine: StateMachine<'_, Core>, stop: Stop, panel: Option<Panel>,
    mut recovery: Recovery, monitor: Option<PowerMonitor>, deadline: Option<Instant>,
) -> io::Result<()> {
    let panel_fd = panel.as_ref().map(|panel| panel.file().as_raw_fd());
    let power_fd = monitor.as_ref().map(PowerMonitor::fd);
    let mut counts = Counts::default();
    let mut last_valid = Instant::now();
    let mut check_power = false;
    loop {
        let lab_remaining = deadline.map(|end| end.saturating_duration_since(Instant::now()));
        if lab_remaining == Some(Duration::ZERO) {
            break;
        }
        if check_power {
            if let Some(monitor) = &monitor {
                if monitor.dispatch()? {
                    machine.mode.changed();
                }
            }
            check_power = false;
        }
        if let Some(panel) = &panel {
            match recovery.step(panel, &mut machine, Instant::now())? {
                Outcome::Ready => {}
                Outcome::Recovered { generation, watchdog } => {
                    let reason = if watchdog.is_some() { "firmware watchdog; panel generation" } else { "panel reset generation" };
                    println!("Touch recovered after {reason} {generation}; input device retained");
                }
                Outcome::Waiting { retry, failure } => {
                    if let Some(error) = failure { eprintln!("Touch panel recovery failed: {error}"); }
                    let ready = events::wait(stop.fd(), None, panel_fd, None, earliest(lab_remaining, retry))?;
                    if ready.stop { break; }
                    continue;
                }
            }
            let state = recovery.admitted();
            match machine.mode.idle_update(
                machine.contacts != 0, || power::usb_online(Path::new(SUPPLY)),
                |supplied| {
                    let guard = panel.guard(state)?;
                    firmware::charger(&mut machine.transport, &guard, supplied)?;
                    println!("Touch charger-noise filter: external-power={}", u8::from(supplied));
                    Ok(())
                },
            ) {
                Ok(()) => {}
                Err(TransferError::Changed) => continue,
                Err(error) => eprintln!("Touch charger-noise filter not applied: {error}"),
            }
        }
        let timeout = earliest(lab_remaining, (machine.contacts != 0).then_some(CONTACT_TIMEOUT));
        let ready = events::wait(stop.fd(), Some(machine.interrupt.as_raw_fd()), panel_fd, power_fd, timeout)?;
        if ready.stop {
            break;
        }
        if ready.timeout {
            machine.release_contacts()?;
            continue;
        }
        check_power = ready.power;
        if ready.panel || !ready.interrupt {
            continue;
        }
        counts.coalesced_edges += (machine.interrupt.consume()? - 1) as u64;
        let packet = match (|| {
            let guard = panel.as_ref().map(|panel| panel.guard(recovery.admitted())).transpose()?;
            firmware::capture(&mut machine.transport, guard.as_ref())
        })() {
            Ok(packet) => packet,
            Err(TransferError::Changed) => {
                machine.release_contacts()?;
                machine.drain_interrupts()?;
                continue;
            }
            Err(error) => return Err(transfer_error(error)),
        };
        if let Some(fault) = machine.watchdog.observe(&packet)? {
            machine.release_contacts()?;
            machine.reset_tracker();
            recovery.watchdog(if fault == 0xfe { WatchdogFault::IdleReset } else { WatchdogFault::Reset });
            eprintln!("Touch firmware watchdog {fault:#04x} after 11 packets; recovering without replacing input device");
            continue;
        }
        if let Some(frame) = packet::decode(&packet)? {
            last_valid = Instant::now();
            counts.valid += 1;
            let slots = machine.core.process(&frame);
            machine.input.publish(slots)?;
            counts.contact_frames += u64::from(!slots.is_empty());
            if slots.len() != machine.contacts || (!slots.is_empty() && counts.valid % 30 == 0) {
                println!("frame={} contacts={}", counts.valid, slots.len());
            }
            machine.contacts = slots.len();
        } else {
            counts.rejected += 1;
            if last_valid.elapsed() > CONTACT_TIMEOUT {
                machine.release_contacts()?;
                machine.core.reset_from(machine.reference);
            }
        }
    }
    machine.input.finish()?;
    println!("valid={} rejected={} contact_frames={} coalesced_edges={}",
        counts.valid, counts.rejected, counts.contact_frames, counts.coalesced_edges);
    Ok(())
}

pub fn launch<Core: Contacts>(args: &[OsString], create: impl FnOnce(&Geometry) -> Core) -> io::Result<()> {
    let started = Instant::now();
    let operation = operation(args)?;
    let installed = operation != Operation::LiveLab;
    let spi = Device::discover(Path::new(BOARD), Path::new(SPI_BUS))?;
    let gpio = Controller::discover(spi.sysfs(), Path::new(GPIO_BUS))?;
    let dir = Path::new(if installed { "/var/lib/uke-touch" } else { "/run" });
    let fitted = |name: &str, lab: &str| dir.join(if installed { name } else { lab });
    let geometry = geometry::read(&fitted("config.ini", "uke-touch-config.ini"))?;
    let reference = exact_cells::<FRAME_SIZE>(&fitted("reference.bin", "uke-touch-reference.bin"))?;
    let reference = packet::decode(&reference)?.ok_or_else(|| io::Error::other("Reference packet is corrupt"))?;
    let mut core = create(&geometry);
    core.reset_from(&reference);
    let image = if installed {
        let image = Image::read(&dir.join("normal.bin"))?;
        gpio.confirm_panel_id()?;
        spi.bind_legacy()?;
        Some(image)
    } else {
        lab_admission()?;
        None
    };
    let mut transport = spi.open(Path::new(BUFFER))?;
    let stop = Stop::open()?;
    let (panel, admitted) = if installed {
        let Some((panel, admitted)) = wait_for_panel(&stop, operation)? else { return Ok(()); };
        (Some(panel), admitted)
    } else {
        (None, State { generation: 0, ready: true })
    };
    if let (Some(panel), Some(image)) = (&panel, &image) {
        let guard = panel.guard(admitted).map_err(transfer_error)?;
        if operation == Operation::ProbeRates {
            return firmware::inspect_rates(&mut transport, &guard).map_err(transfer_error);
        }
        firmware::start(&mut transport, &guard, image, false).map_err(transfer_error)?;
        guard.check().map_err(transfer_error)?;
    } else {
        firmware::check_resident(&mut transport).map_err(transfer_error)?;
    }
    let monitor = (operation == Operation::Daemon).then(PowerMonitor::open).transpose()?;
    let interrupt = gpio.interrupt()?;
    let input = Input::create(&geometry)?;
    println!("Touch input ready in {} ms; slots={}", started.elapsed().as_millis(), super::input::FINGER_SLOTS);
    if operation == Operation::Daemon {
        events::notify(c"READY=1\nSTATUS=Touch input ready")?;
    }
    let machine = StateMachine {
        input, interrupt, transport, core, reference: &reference, image: image.as_ref(),
        mode: Mode::default(), watchdog: Watchdog::default(), contacts: 0,
    };
    let deadline = (operation == Operation::LiveLab).then(|| Instant::now() + LAB_LIMIT);
    run(machine, stop, panel, Recovery::new(admitted), monitor, deadline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_only_the_retained_direct_command_routes() {
        assert_eq!(operation(&["--daemon".into()]).unwrap(), Operation::Daemon);
        assert_eq!(operation(&["--live-lab".into()]).unwrap(), Operation::LiveLab);
        assert_eq!(operation(&["--probe-game-rates".into()]).unwrap(), Operation::ProbeRates);
        assert!(operation(&[]).is_err());
        assert!(operation(&["--write".into()]).is_err());
        assert!(operation(&["--daemon".into(), "override".into()]).is_err());
        let lab = Duration::from_secs(10);
        assert_eq!(earliest(Some(lab), Some(CONTACT_TIMEOUT)), Some(CONTACT_TIMEOUT));
        assert_eq!(earliest(Some(lab), None), Some(lab));
        assert_eq!(earliest(None, None), None);
    }
}
