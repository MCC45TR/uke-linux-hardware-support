// SPDX-License-Identifier: MIT

use super::{dnf_configuration, progress::Progress, journal::{self, Phase, Record}, repositories, repository_selection as repo, saved_channel,
    solver_policy::{self, Package}, solver_session::{self, Scratch, Session}, stored_transaction::{Action, Change}, unique_ids, CHANNELS};
use crate::{boot, output, resize::maintenance, state};
use serde_json::{json, Value};
use std::ffi::{CStr, OsString};
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::mem::MaybeUninit;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const CONFIG: &str = "/etc/uke-control";
const UPDATER: &str = "/usr/bin/uke-kernel-update";

struct Options<'a> { channel: Option<&'a str>, mode: &'static str, dry: bool, yes: bool }

fn options<'a>(group: &str, words: &'a [OsString], as_json: bool) -> Result<Options<'a>, String> {
    let (channel, mode, flags) = if group == "update" { (None, "update", words) }
    else {
        let [operation, tail @ ..] = words else { return Err("Usage: uke-control channel status|select CHANNEL|set CHANNEL|sync [--dry-run] [--yes]".into()) };
        match operation.to_str() {
            Some("sync") => (None, "sync", tail),
            Some("set") => {
                let [channel, flags @ ..] = tail else { return Err("Channel selection requires stable or dev".into()) };
                let channel = channel.to_str().filter(|value| CHANNELS.iter().any(|(channel, _)| channel == value))
                    .ok_or("Channel selection requires stable or dev")?;
                (Some(channel), "set", flags)
            }
            Some(channel @ ("stable" | "dev")) => (Some(channel), "set", tail),
            _ => return Err(format!("Unknown channel: {}", operation.to_string_lossy())),
        }
    };
    let (mut dry, mut yes) = (false, false);
    for flag in flags {
        match flag.to_str() {
            Some("--dry-run") | Some("--check") if flag == "--dry-run" || mode == "update" => {
                if dry { return Err("Duplicate preview option".into()); }
                dry = true;
            }
            Some("--yes") if !yes => yes = true,
            Some("--yes") => return Err("Duplicate --yes".into()),
            _ => return Err(format!("Unknown package option: {}", flag.to_string_lossy())),
        }
    }
    if as_json && !dry && !yes { return Err("--json package changes require --yes; use --dry-run or --check for a preview".into()); }
    Ok(Options { channel, mode, dry, yes })
}

fn emit(payload: &Value, json: bool, title: &str) -> Result<String, String> {
    let report = output::result(payload.to_string().as_bytes(), json)?;
    Ok(if json { report } else { format!("{title}\n{report}") })
}

fn uname() -> Result<String, String> {
    let mut info = MaybeUninit::<libc::utsname>::uninit();
    if unsafe { libc::uname(info.as_mut_ptr()) } != 0 { return Err("Cannot read running kernel identity".into()); }
    let info = unsafe { info.assume_init() };
    Ok(unsafe { CStr::from_ptr(info.release.as_ptr()) }.to_string_lossy().into_owned())
}

struct Prepared {
    attempt: Scratch,
    changes: Vec<Change>,
    kernel_release: Option<String>,
    selected_kernel: Option<String>,
    fallback: bool,
    activation_pending: bool,
    retention_reason: Option<&'static str>,
    retained: std::collections::BTreeMap<String, &'static str>,
}

fn kernel_state() -> Result<Option<crate::kernel_update::transaction::Update>, String> {
    use crate::{install_profile::stored::Directory, kernel_update::record};
    let dir = match Directory::open(Path::new("/var/lib/senemos/kernel-update"), false) {
        Ok(dir) => dir,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot verify the kernel update state directory".into()),
    };
    record::Record::load(&dir, c"userdata.state").map(|saved| saved.map(|record| record.policy))
        .map_err(|_| "Cannot verify the A/B update record. Inspect sudo uke-control update status".into())
}

fn execute(mut options: Options<'_>, as_json: bool) -> Result<String, String> {
    state::require_root()?;
    boot::require_board()?;
    let ui = Progress::new(as_json);
    let state = Path::new(state::DIRECTORY);
    let config = Path::new(CONFIG);
    let _manager = state::lock(state, false)?;
    let state_dir = repo::trusted_directory(state)?;
    let pending = saved_channel(&state.join("channel-pending"))?;
    let mut operation = Record::read(&state.join("channel-operation"))?;
    if state.join("channel-operation.new").try_exists().map_err(|_| "Cannot inspect operation record")? {
        return Err("An interrupted operation-record write exists; inspect it before another mutation".into());
    }
    if let Some(channel) = pending.as_deref() {
        if options.mode == "set" { return Err("An interrupted channel transaction exists; run channel sync".into()); }
        let previous = operation.as_mut().ok_or("The pending transaction predates phase receipts; inspect RPM history and boot state before any retry")?;
        if previous.channel() != channel { return Err("Pending channel and operation identity differ".into()); }
        let completed = if options.mode == "update" { ui.busy("Checking interrupted update", || previous.completed_boot())? } else { None };
        if options.dry {
            let mut report = previous.report();
            if completed.is_some() {
                report["update_can_finalize"] = true.into();
                report["resume_action"] = "resume_selection_finalization".into();
                report["kernel_already_active"] = true.into();
            }
            return emit(&report, as_json, "Pending package operation");
        }
        if let Some(lock) = &completed { previous.acknowledge_boot(lock); }
        if previous.phase() == Phase::RpmStarted { return Err(journal::UNKNOWN_RPM.into()); }
        if options.mode == "update" && previous.update_can_finish() {
            return journal::resume_finalization(previous, options.yes, as_json);
        }
        if !matches!(previous.phase(), Phase::Prepared | Phase::Repositories)
            || (options.mode == "update" && previous.mode() != "update") {
            return Err("Inspect sudo uke-control channel sync --dry-run before resuming the existing operation with channel sync".into());
        }
        options.mode = CHANNEL_MODE.iter().find(|&&mode| mode == previous.mode()).copied().ok_or("Invalid package operation mode")?;
    } else if operation.as_ref().is_some_and(|record| !matches!(record.phase(), Phase::Prepared | Phase::Repositories | Phase::Complete)) {
        return Err("A package operation lost its pending marker; inspect RPM history before proceeding".into());
    }
    let (main, _dnf) = ui.busy("Reading configuration", || {
        let main = dnf_configuration("--dump-main-config")?;
        let lock = repo::lock_dnf(&main)?;
        Ok((main, lock))
    })?;
    unique_ids(&main)?;
    let group_config = dnf_configuration("--dump-repo-config=*")?;
    let repos = repositories(&group_config)?;
    let saved = saved_channel(&config.join("channel"))?;
    let selected = pending.as_deref().or(options.channel)
        .or_else(|| super::current_channel(&repos, saved.as_deref())).ok_or(super::CHANNEL_HINT)?;
    let project = CHANNELS.iter().find_map(|(name, project)| (*name == selected).then_some(*project)).ok_or("Unknown COPR channel")?;
    let release = repo::installed_release()?;
    let repositories = repo::plan(&repos, selected, release.target)?;
    let scratch = Scratch::new(state)?;
    let mut session = ui.busy("Checking repository key", || {
        Session::open(&main, &group_config, release, selected, &scratch)
    })?;
    let update = options.mode == "update";
    let synchronize = options.mode == "sync";
    let installed_text = ui.busy("Reading installed packages", || session.installed())?;
    let installed = Package::parse(&installed_text)?;
    let running = uname()?;
    let baseline = kernel_state()?;
    // Drop only the failed attempt, including partial RPMs. Keep the successful
    // directory alive through signature verification and the single replay.
    let (plan, recovered) = solver_session::prepare_with_recovery(|fresh| {
        let attempt = Scratch::new(scratch.path())?;
        if fresh {
            ui.note("Retrying with a fresh package cache...");
            session.use_private_cache(&attempt)?;
        }
        let available_text = ui.busy("Reading package lists", || session.available())?;
        let available = Package::parse(&available_text)?;
        let proposal = solver_policy::plan(&installed, &available, &repositories.ids, &session.repository, selected, &session.dist, synchronize, baseline.as_ref())?;
        let changes = session.store(&attempt.path().join("transaction"), &installed, &available, &proposal, update, synchronize, ui)?;
        Ok(Prepared {
            attempt, changes, kernel_release: proposal.kernel_release.map(str::to_owned),
            selected_kernel: proposal.selected_kernel, fallback: proposal.fallback,
            activation_pending: proposal.selected_release.is_some_and(|release| release != running),
            retention_reason: proposal.kernel_retention_reason, retained: proposal.retained,
        })
    })?;
    let Prepared { attempt, changes, kernel_release, .. } = plan;
    let staged = attempt.path().join("transaction");
    let helper_required = kernel_release.is_some();
    let helper_ready = fs::symlink_metadata(UPDATER).is_ok_and(|meta| meta.is_file() && meta.uid() == 0 && meta.nlink() == 1
        && meta.mode() & 0o022 == 0 && meta.mode() & 0o111 != 0);
    let helper_provided = changes.iter().filter(|change| change.nevra.starts_with("uke-control-")
        || change.nevra.starts_with("uke-kernel-update-")).filter_map(|change| change.rpm.as_deref()).any(|path| {
        use crate::process;
        use std::process::Command;
        use std::time::Duration;
        let mut rpm = Command::new("/usr/bin/rpm");
        rpm.args(["-qp", "--qf", "%{NAME}\n[%{FILENAMES}\n]"]).arg(path);
        process::capture(&mut rpm, Duration::from_secs(10), 8 << 20).is_ok_and(|(status, output)| {
            let mut lines = output.split(|&byte| byte == b'\n').skip_while(|line| line.starts_with(b"warning: "));
            status.success() && matches!(lines.next(), Some(b"uke-kernel-update" | b"uke-control")) && lines.any(|line| line == UPDATER.as_bytes())
        })
    });
    let sum = |bytes: Vec<u64>| bytes.into_iter().try_fold(0u64, u64::checked_add).ok_or("Package size estimate overflow");
    let mut report = json!({"schema": "org.uke.control.packages.v1", "channel": selected, "copr": project,
        "mode": if synchronize { "synchronize" } else { "upgrade" },
        "recovery_action": if recovered { "retried_with_private_cache" } else { "none" },
        "selected_kernels": plan.selected_kernel.as_deref().unwrap_or_default(), "test_kernel_fallback": plan.fallback,
        "kernel_activation_pending": plan.activation_pending,
        "kernel_retention_reason": plan.retention_reason.unwrap_or_default(),
        "kernel_update_notice": match plan.retention_reason {
            Some("previously_failed_kernel") => "A failed kernel remains blocked. Keep the approved kernel until a newer build is available.",
            Some("incomplete_kernel_set") => "Kernel packages are incomplete. The next update will check again.",
            Some("pending_kernel_trial") => "A kernel trial is pending. Check sudo uke-control update status before rebooting.",
            Some("protected_boot_profile") => "The current boot profile cannot be safely replaced. Check sudo uke-control update status.",
            _ => "",
        },
        "retained_packages": plan.retained.iter().map(|(package, reason)| json!({"package": package, "reason": reason})).collect::<Vec<_>>(),
        "packages": changes.iter().map(|change| json!({"action": change.action.text(), "package": change.nevra, "repository": change.repository})).collect::<Vec<_>>(),
        "boot_helper": {"required": helper_required, "ready": helper_ready, "provided_by_transaction": helper_provided},
        "space": {"download_upper_bound_bytes": sum(changes.iter().map(|change| change.archive_bytes).collect())?,
            "rpm_payload_inbound_bytes": sum(changes.iter().filter(|change| change.rpm.is_some()).map(|change| change.install_bytes).collect())?,
            "rpm_payload_outbound_bytes": sum(changes.iter().filter(|change| matches!(change.action, Action::Replaced | Action::Remove))
                .map(|change| change.install_bytes).collect())?,
            "staging_peak_bytes": null, "estimate_complete": false, "native_rpm_space_checks_required": true, "kernel_removal_planned": false,
            "filesystems": [solver_session::space(Path::new("/")), solver_session::space(&session.cache),
                solver_session::space(Path::new("/usr/lib/senemos/kernel-updates")), solver_session::space(Path::new("/run"))]},
        "preview_only": options.dry, "operation_completed": false, "reboot_requested": false});
    if options.dry {
        return if ui.enabled { Ok(ui.review(&report)) } else { emit(&report, as_json, "Package plan") };
    }
    let before = repo::root_read(Path::new(repo::OVERRIDES))?.unwrap_or_default();
    if changes.is_empty() && !helper_required && pending.is_none() && operation.as_ref().is_none_or(|record| record.phase() == Phase::Complete)
        && saved.as_deref() == Some(selected) && repositories.definitions.is_empty() && before == repositories.overrides
        && repo::verify(&repositories, selected, project).is_ok() {
        report["operation_completed"] = true.into();
        report["up_to_date"] = true.into();
        if ui.enabled { return Ok(ui.review(&report)); }
        return emit(&report, as_json, "Packages are up to date");
    }
    let _maintenance = maintenance::lock(Path::new("/run/uke-control-maintenance.lock"), true)?;
    for request in ["/run/initramfs/etc/uke-layout/request.json", "/run/initramfs/etc/uke-resize-system.request"] {
        if Path::new(request).try_exists().map_err(|_| "Cannot inspect offline maintenance state")? {
            return Err("Offline storage maintenance is prepared; resolve it before package changes".into());
        }
    }
    if helper_required && !helper_ready && !helper_provided {
        return Err("The boot helper is missing or untrusted and this plan does not provide it. No packages changed".into());
    }
    if ui.enabled {
        report["repository_changes"] = (!repositories.definitions.is_empty() || before != repositories.overrides).into();
        print!("{}", ui.review(&report));
        io::stdout().flush().map_err(|_| "Cannot display the package plan")?;
    } else if !as_json { print!("{}", emit(&report, false, "Package plan")?); }
    if !options.yes {
        print!("Apply these package and repository changes? [y/N] ");
        io::stdout().flush().map_err(|_| "Cannot display package confirmation")?;
        let mut answer = String::new();
        io::stdin().lock().take(8).read_line(&mut answer).map_err(|_| "Cancelled; no channel changes")?;
        if !matches!(answer.as_str(), "y\n" | "Y\n" | "y" | "Y") { return Err("Cancelled; no channel changes".into()); }
    }
    if !changes.is_empty() { session.signatures(&scratch, &changes, ui)?; }
    if helper_required && kernel_state()? != baseline {
        return Err("Kernel approval changed after the preview. Run sudo uke-control update --check again".into());
    }
    let config_dir = repo::trusted_directory(config)?;
    let _signals = repo::CriticalSignals::block()?;
    let mut record = Record::prepare(operation.as_ref().filter(|_| pending.is_some()), selected, options.mode, kernel_release.as_deref())?;
    record.checkpoint(Phase::Prepared, state, &state_dir)?;
    if pending.is_none() {
        repo::commit(&state.join("channel-repositories.before"), &state_dir, &before, 0o600)?;
        repo::commit(&state.join("channel-pending"), &state_dir, &format!("{selected}\n"), 0o600)?;
    }
    record.checkpoint(Phase::Repositories, state, &state_dir)?;
    ui.note("Applying repository settings...");
    repo::publish(&repositories, selected, project)?;
    let serialized = if changes.is_empty() { "{\"version\":\"1.0\",\"rpms\":[]}\n".into() } else {
        fs::read_to_string(staged.join("transaction.json")).map_err(|_| "Cannot retain reviewed package transaction")?
    };
    repo::commit(&state.join("channel-transaction.json"), &state_dir, &serialized, 0o600)?;
    if !changes.is_empty() {
        session.import_key(&changes)?;
        record.checkpoint(Phase::RpmStarted, state, &state_dir)?;
        // DNF owns the terminal while it reports the actual RPM transaction.
        ui.note("Installing packages...");
        session.replay(&staged, as_json, &format!("uke-control channel {selected} {}", options.mode))?;
    }
    record.checkpoint(Phase::RpmComplete, state, &state_dir)?;
    if helper_required { ui.note("Checking kernel activation..."); }
    record.finalize(state, &state_dir, config, &config_dir, as_json)?;
    report["operation_id"] = record.id().into();
    report["operation_completed"] = true.into();
    report["retained_kernels_preserved"] = true.into();
    report["physical_boot_verified"] = Value::Null;
    let title = if synchronize { "Channel synchronized" } else if update { "Packages updated" } else { "Channel selected" };
    if ui.enabled {
        let next = if plan.activation_pending { " Check sudo uke-control update status before rebooting." } else { "" };
        return Ok(format!("{title}. Operation {}.{next}\n", record.id()));
    }
    emit(&report, as_json, title)
}

const CHANNEL_MODE: [&str; 3] = ["sync", "set", "update"];

pub fn run(group: &str, words: &[OsString], as_json: bool) -> Result<String, (String, u8)> {
    if group == "update" && words.first().is_some_and(|w| w == "repair") {
        return repo::configure(None, &words[1..], as_json);
    }
    let options = options(group, words, as_json).map_err(|error| (error, 2))?;
    execute(options, as_json).map_err(|error| (error, 1))
}
