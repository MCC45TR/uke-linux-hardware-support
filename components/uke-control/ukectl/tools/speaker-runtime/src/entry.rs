// SPDX-License-Identifier: GPL-2.0-only
// Ported from Uke's protected speaker runtime helper.

use std::ffi::{CString, OsString};
use std::mem;
use std::path::{Path, PathBuf};

use crate::acdb;
use crate::alsa::Control;
use crate::calibration::Result;
use crate::persist::read_calibration;
use crate::provision::{self, State, REJECTED};

const USAGE: &str = "usage: uke-speaker-runtime [--check|--load|--ensure-loaded|--status|--has-control|--gain-readiness] [--acdb PATH] [--persist-directory RO_PATH] [--card ALSA_ID]";

#[derive(Clone, Copy, Eq, PartialEq)]
enum Operation { Check, Load, EnsureLoaded, Status, HasControl, GainReadiness }

struct Options {
    operation: Operation,
    persist: PathBuf,
    acdb: PathBuf,
    card: CString,
}

impl Options {
    fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self> {
        let mut options = Self {
            operation: Operation::Check,
            persist: PathBuf::from("/mnt/vendor/persist/audio"),
            acdb: PathBuf::from("/var/cache/uke-speaker-runtime/Forte_acdb_cal.acdb"),
            card: c"hw:POCOPadX1".to_owned(),
        };
        let mut args = args.into_iter();
        let mut operations = 0usize;
        while let Some(arg) = args.next() {
            options.operation = match arg.to_str() {
                Some("--check") => Operation::Check,
                Some("--load") => Operation::Load,
                Some("--ensure-loaded") => Operation::EnsureLoaded,
                Some("--status") => Operation::Status,
                Some("--has-control") => Operation::HasControl,
                Some("--gain-readiness") => Operation::GainReadiness,
                Some("--persist-directory") => { options.persist = args.next().ok_or(USAGE)?.into(); continue; }
                Some("--acdb") => { options.acdb = args.next().ok_or(USAGE)?.into(); continue; }
                Some("--card") => { options.card = CString::new(args.next().ok_or(USAGE)?.as_encoded_bytes()).map_err(|_| USAGE)?; continue; }
                _ => return Err(USAGE),
            };
            operations += 1;
        }
        if operations > 1 { return Err(REJECTED); }
        Ok(options)
    }
}

fn gain_readiness(control: Result<Control>) -> i32 {
    let mut authenticated = false;
    let mut state = None;
    if let Ok(control) = control {
        authenticated = control.available();
        if authenticated { state = control.status().ok(); }
    }
    let name = state.map_or("unavailable", State::name);
    let provisioned = state.is_some_and(State::provisioned);
    let running = state == Some(State::Running);
    println!(concat!(
        "{{\"schema_version\":1,\"requested_gain_ceiling\":243,\"binary_gain_ceiling\":223,",
        "\"gain_243_admissible\":false,\"decision\":\"blocked\",\"authenticated_interface\":{},",
        "\"protection_state\":\"{}\",\"provisioned\":{},\"protected_graph_running\":{},",
        "\"physical_evidence\":{{\"dsp_protection_mode\":\"unverified\",",
        "\"electrical_calibration_and_physical_binding\":\"unverified\",\"gain_transfer_function\":\"unverified\",",
        "\"vi_mapping_scaling_continuity\":\"unverified\",\"power_limit\":\"unverified\",",
        "\"coil_temperature_limit\":\"unverified\",\"excursion_limit\":\"unverified\",",
        "\"fault_response_deadline\":\"unverified\"}},\"physical_protection_qualified\":false}}"
    ), authenticated, name, provisioned, running);
    2
}

fn protect_memory() -> Result<()> {
    let core = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &core) } != 0
        || unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong) } != 0
    {
        return Err(REJECTED);
    }
    Ok(())
}

fn stage(control: Option<&Control>, generic: &Path, persist: &Path) -> Result<()> {
    let parameters = acdb::read(generic)?;
    if unsafe { libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE) } != 0 {
        return Err(REJECTED);
    }
    let calibration = read_calibration(persist)?;
    if let Some(control) = control {
        let mut transaction = 0u32;
        let size = mem::size_of_val(&transaction);
        let got = unsafe { libc::getrandom(std::ptr::from_mut(&mut transaction).cast(), size, 0) };
        if got != size as isize || transaction == 0 { return Err(REJECTED); }
        provision::load(|frame| control.write(frame), &calibration, &parameters, transaction)?;
    }
    Ok(())
}

fn run(options: Options) -> Result<i32> {
    match options.operation {
        Operation::GainReadiness => return Ok(gain_readiness(Control::open(&options.card, true))),
        Operation::HasControl => return Ok(i32::from(!Control::open(&options.card, true)?.available())),
        Operation::Status => {
            let control = Control::open(&options.card, true)?;
            println!("{{\"schema_version\":1,\"state\":\"{}\",\"gain_ceiling\":223,\"physical_protection_qualified\":false}}", control.status()?.name());
            return Ok(0);
        }
        _ => {}
    }
    protect_memory()?;
    let apply = matches!(options.operation, Operation::Load | Operation::EnsureLoaded);
    let mut control = None;
    if apply {
        if unsafe { libc::geteuid() } != 0 { return Err(REJECTED); }
        let mut selected = Control::open(&options.card, false)?;
        selected.lock()?;
        if options.operation == Operation::EnsureLoaded {
            let state = selected.status()?;
            if state.provisioned() {
                println!("Protected speaker parameters already staged; no data read or write.");
                return Ok(0);
            }
            if state != State::Empty { return Err(REJECTED); }
        }
        control = Some(selected);
    }
    stage(control.as_ref(), &options.acdb, &options.persist)?;
    if apply {
        println!("Speaker parameters staged; playback still requires the protected kernel graph.");
    } else {
        println!("Read-only calibration consistency and generic DSP data checks passed.");
    }
    Ok(0)
}

pub fn run_cli(args: impl IntoIterator<Item = OsString>) -> i32 {
    match Options::parse(args).and_then(run) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("uke-speaker-runtime: {error}");
            1
        }
    }
}
