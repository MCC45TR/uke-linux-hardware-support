// SPDX-License-Identifier: MIT

use super::{allocation, capabilities, executor, fastboot, gpt, native_tool, policy, records, shutdown, storage, worker};
use crate::{collection, state, sysfs::Sysfs};
use serde_json::{json, Value};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{IsTerminal, Read, Seek, SeekFrom};
use std::os::fd::FromRawFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::Command;

enum Outcome { Cancelled, Refused(String) }
impl From<String> for Outcome { fn from(message: String) -> Self { Self::Refused(message) } }
impl From<&str> for Outcome { fn from(message: &str) -> Self { Self::Refused(message.into()) } }
type Reply<T> = Result<T, Outcome>;

struct Dialog(PathBuf);

impl Dialog {
    fn answer<'a>(&self, options: impl IntoIterator<Item = &'a str>) -> Reply<String> {
        let fd = unsafe { libc::memfd_create(c"uke-layout-dialog".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 { return Err("Cannot allocate private terminal UI output".into()); }
        let mut response = unsafe { File::from_raw_fd(fd) };
        let mut command = Command::new(&self.0);
        command.env_clear().env("PATH", "/usr/sbin:/usr/bin").env("LC_ALL", "C.UTF-8").env("HOME", "/").env("TERM", "xterm-256color")
            .args(["--mouse", "--backtitle", "Uke storage manager", "--no-collapse", "--output-fd"]).arg(fd.to_string())
            .args(options);
        // Only the dialog child inherits this private output descriptor.
        unsafe {
            command.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 || libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let status = command.status().map_err(|_| "Cannot open terminal dialog")?;
        if matches!(status.code(), Some(1 | 255)) || status.signal() == Some(libc::SIGINT) { return Err(Outcome::Cancelled); }
        if !status.success() { return Err("Terminal dialog failed".into()); }
        response.seek(SeekFrom::Start(0)).map_err(|_| "Cannot rewind terminal dialog response")?;
        let mut text = String::new();
        response.take(16385).read_to_string(&mut text).map_err(|_| "Cannot read terminal selection")?;
        if text.len() > 16384 || text.contains('\0') { return Err("Invalid or oversized terminal selection".into()); }
        Ok(text)
    }

    fn input(&self, prompt: &str, initial: &str) -> Reply<String> { self.answer(["--inputbox", prompt, "12", "78", initial]) }

    fn menu(&self, prompt: &str, choices: impl IntoIterator<Item = impl AsRef<str>>) -> Reply<String> {
        let choices = choices.into_iter().map(|item| item.as_ref().to_owned()).collect::<Vec<_>>();
        self.answer(["--menu", prompt, "22", "90", "13"].into_iter().chain(choices.iter().map(String::as_str)))
    }

    fn notice(&self, message: &str) -> Reply<()> { self.answer(["--msgbox", message, "24", "95"]).map(|_| ()) }

    fn approve(&self, message: &str) -> Reply<()> { self.answer(["--defaultno", "--yesno", message, "20", "90"]).map(|_| ()) }

    fn filesystem(&self, only_userdata: bool, current: &str, caps: &[Value]) -> Reply<String> {
        let mut choices = Vec::new();
        for capability in caps {
            let Some(kind) = capability["filesystem"].as_str() else { continue };
            if capability["available"] != true || (only_userdata && !matches!(kind, "ext4" | "f2fs" | "btrfs" | "xfs")) { continue; }
            choices.push(kind);
            choices.push(if kind == current { "Current filesystem" } else { capability["limitation"].as_str().unwrap_or("Native formatter and checker") });
        }
        if choices.is_empty() { return Err("No reviewed native filesystem tools are installed".into()); }
        self.menu("Filesystem for this volume", choices)
    }

    fn request(&self, single: bool, fs: &str, caps: &[Value]) -> Reply<Value> {
        let mut request = json!({"schema": 1, "format": "uke-multiboot-request", "action": if single { "restore-default" } else { "setup" },
            "keep_userdata": true, "advanced": false, "userdata_filesystem": fs, "partitions": []});
        if single { return Ok(request); }
        let roles = self.answer(["--separate-output", "--checklist", "Select volumes. Userdata keeps the rest of the original pool and must be at least 64 GiB.",
            "23", "92", "10", "esp", "EFI system partition (512 MB to 4 GiB)", "on", "linux_boot", "Separate Linux boot (at least 512 MB)", "on",
            "linux", "Linux root (at least 40 GiB)", "on", "linux_swap", "Linux swap (at least 1 GiB)", "off",
            "windows", "Windows root / NTFS (at least 50 GiB)", "off", "shared", "Shared data", "off", "linux2", "Second Linux root (at least 40 GiB)", "off"])?;
        let advanced = self.menu("Layout options", ["standard", "Standard labels and order", "advanced", "Custom labels and order with userdata first"])? == "advanced";
        request["advanced"] = advanced.into();
        let mut picks = Vec::new();
        for role in roles.lines().filter(|role| !role.is_empty()) {
            if role == "userdata" || allocation::known_role(role) != Some(role) { return Err("Invalid layout role selection".into()); }
            let initial = match role { "esp" | "linux_boot" => "1", "linux_swap" => "8", "windows" => "50", _ => "40" };
            let size = self.input(&format!("Size for {role} (numeric amount)"), initial)?;
            let unit = self.menu(&format!("Unit for {role}"), ["GiB", "Binary gibibytes", "GB", "Decimal gigabytes",
                "MiB", "Binary mebibytes", "MB", "Decimal megabytes", "%", "Percent of original userdata pool"])?;
            let filesystem = match role { "esp" => "fat32".into(), "windows" => "ntfs".into(), "linux_swap" => "linux-swap".into(),
                _ => self.filesystem(false, "", caps)? };
            let mut row = json!({"role": role, "size": size, "unit": unit, "filesystem": filesystem});
            if advanced { row["label"] = self.input(&format!("GPT label for {role} (unique ASCII identifier, at most 36 characters)"), role)?.into(); }
            picks.push(row);
        }
        if advanced {
            let mut order = vec!["userdata"];
            order.extend(picks.iter().filter_map(|row| row["role"].as_str()));
            let confirmed = self.input("Partition role order, separated by spaces. Keep userdata first.", &order.join(" "))?;
            request["order"] = json!(confirmed.split_ascii_whitespace().collect::<Vec<_>>());
        }
        request["partitions"] = picks.into();
        Ok(request)
    }
}

pub(super) fn power() -> Result<(), String> {
    let sys = Sysfs::new(Path::new("/sys"))?;
    let mut batteries = 0;
    let mut external = false;
    for item in sys.entries(Path::new("/sys/class/power_supply"))? {
        let kind = sys.attribute(&item.join("type"))?.ok_or("Power supply type is unavailable")?;
        if kind == "Battery" {
            let percent = sys.attribute(&item.join("capacity"))?.ok_or("Battery capacity is unavailable")?;
            if !(50..=100).contains(&state::decimal(&percent)?) { return Err("At least 50% battery is required".into()); }
            if sys.attribute(&item.join("health"))?.as_deref() != Some("Good") { return Err("Battery health is not good".into()); }
            batteries += 1;
        } else { external |= sys.attribute(&item.join("online"))?.as_deref() == Some("1"); }
    }
    if batteries != 1 || !external { return Err("One healthy battery and external power are required".into()); }
    Ok(())
}

fn summary(plan: &Value) -> String {
    let field = |key: &str| plan[key].as_str().unwrap_or("");
    let size = |value: &Value| format!("{:.2} GiB", value.as_u64().unwrap_or_default() as f64 / (1u64 << 30) as f64);
    let mut output = format!("Uke boot layout\n\nOriginal userdata pool: {}\nProtected OEM records: {}\nExecution: {}\n",
        size(&plan["pool"]["original_bytes"]), plan["protected_records"].as_array().map_or(0, Vec::len), field("route"));
    for (key, heading) in [("old_rows", "Current layout"), ("new_rows", "Proposed layout")] {
        let _ = writeln!(output, "\n{heading}");
        for row in plan[key].as_array().into_iter().flatten() {
            let _ = writeln!(output, "  {:17} {:13} {}", row["label"].as_str().unwrap_or(""), size(&row["bytes"]), row["filesystem"].as_str().unwrap_or(""));
        }
    }
    let preserve = if plan["preserve_userdata"] == true { "yes" } else { "NO - ERASE" };
    let _ = writeln!(output, "\nPreserve userdata files: {preserve}\nFinish: {}\nPlan: {}", field("finish"), field("sha256"));
    for reason in plan["blockers"].as_array().into_iter().flatten().filter_map(Value::as_str) { let _ = writeln!(output, "BLOCKED: {reason}"); }
    output
}

fn instructions(plan: &Value) -> String {
    let target = if plan["request"]["action"] == "restore-default" { Some("userdata") } else {
        plan["new_rows"].as_array().into_iter().flatten().find(|row| matches!(row["role"].as_str(), Some("linux" | "linux2")))
            .and_then(|row| row["label"].as_str())
    };
    let hint = target.map_or_else(|| "Use the installation guide for the selected operating system and its matching boot image.".to_owned(),
        |name| format!("In fastboot, flash the matching system image to {name}. Check its documented boot image and root partition before booting."));
    format!("{hint}\n\nKeep the external GPT journal alongside an independent backup of your files.")
}

fn prepare(single: bool, dry_run: bool) -> Reply<()> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() { return Err("An interactive terminal is required".into()); }
    let storage = storage::open()?;
    power()?;
    let dialog = Dialog(native_tool("dialog").ok_or("Required native tool is unavailable: dialog")?);
    for tool in ["dmsetup", "wipefs"] {
        native_tool(tool).ok_or_else(|| format!("Required native tool is unavailable: {tool}"))?;
    }
    dialog.notice("The layout uses only the original userdata extent and proven project-created children. Back up your files first. Existing multiboot layouts require the original GPT archive and a completed creation receipt.")?;
    let parent = PathBuf::from(dialog.input("Existing root-owned private journal directory on a separate ext4 or XFS disk.", "")?);
    let directory = records::trusted(&parent)?;
    storage::external_journal(&parent, &directory, &storage.identity)?;
    if collection::available(&directory)? < collection::DISK_RESERVE + (16 << 20) { return Err("External journal needs free space for GPT records and its operating reserve".into()); }
    let mut entropy = [0u8; 16];
    if unsafe { libc::getrandom(entropy.as_mut_ptr().cast(), entropy.len(), 0) } != entropy.len() as isize { return Err("Cannot allocate an independent layout operation ID".into()); }
    let mut operation = String::from("uke-layout-");
    for byte in entropy { let _ = write!(operation, "{byte:02x}"); }
    let job = parent.join(operation);
    let job_dir = records::create(&job)?;
    let previous = dialog.input("Original same-device GPT backup directory. Leave blank only when userdata still has its original layout.", "")?;
    let baseline = job.join("original-gpt");
    let current = storage.table["partitions"].as_array().ok_or("Cannot identify current GPT partitions")?;
    let original = if previous.is_empty() {
        if current.iter().any(|row| row["label"] != "userdata" && row["label"].as_str().and_then(allocation::known_role).is_some()) {
            return Err("An existing multiboot layout requires a verified original GPT backup".into());
        }
        records::snapshot(&baseline, &storage.identity, &gpt::regions(&storage.disk, storage.identity["bytes"].as_u64().ok_or("Missing target capacity")?,
            4096, &storage.table)?)?
    } else { records::copy_original(Path::new(&previous), &baseline, &storage.identity)? };
    let ownership = if storage.table["partitions"] != original.table["partitions"] {
        let path = PathBuf::from(dialog.input("Completed uke-control ownership.json receipt for the current child partitions", "")?);
        records::copy_receipt(&path, &job_dir)?;
        Some(job.join("previous-ownership.json"))
    } else { None };
    let preserve = dialog.menu("Userdata file policy", ["preserve", "Preserve the verified filesystem and files",
        "recreate", "Erase userdata and create a new Linux filesystem with two approvals"])? == "preserve";
    let caps = capabilities();
    let fs = if preserve { storage.filesystem.name.clone() } else { dialog.filesystem(true, &storage.filesystem.name, &caps)? };
    let request = dialog.request(single, &fs, &caps)?;
    let proposed = |fastboot| policy::plan(policy::Evidence { disk: &storage.disk, table: &storage.table, identity: &storage.identity,
        filesystem: &storage.filesystem, usage: &storage.usage, force_shutdown: Path::new("/run/uke-control-layout-require-shutdown").exists() },
        policy::Request { allocation: &request, original: &original, ownership: ownership.as_deref(), preserve, fastboot, available: &caps });
    let mut plan = proposed(true)?.0;
    if plan["route"] == "direct" && dialog.menu("After successful conversion", ["fastboot", "Enter fastboot and flash the matching system image", "stay", "Stay in Linux"])? == "stay" {
        plan = proposed(false)?.0;
    }
    plan["schema"] = (if dry_run { "org.uke.control.layout.preview.v1" } else { worker::PLAN }).into();
    plan["firmware_profile"] = records::PROFILE.into();
    let journal = storage::external_journal(&job, &job_dir, &storage.identity)?;
    plan["journal"] = journal;
    plan["fastboot_available"] = fastboot().into();
    let plan = records::save_sealed(&job_dir, "plan.json", plan)?;
    let preview = summary(&plan);
    println!("{preview}\nJournal: {}", job.display());
    if dry_run {
        dialog.notice(&format!("{preview}\nRead-only preview. The private journal contains the proposed layout."))?;
        return Ok(());
    }
    if plan["route"] == "blocked" {
        dialog.notice(&format!("{preview}\nThe selected layout has blockers. Review the saved plan."))?;
        return Err("Storage layout plan was blocked".into());
    }
    if plan["no_changes_required"] == true {
        dialog.notice("The requested layout and userdata size already match.")?;
        return Ok(());
    }
    let offline = plan["route"] == "shutdown";
    let fastboot = plan["finish"] == "fastboot";
    if offline && !fastboot { return Err("Offline conversion requires the final fastboot route".into()); }
    if fastboot && plan["fastboot_available"] != true { return Err("Bound bootloader restart support is unavailable".into()); }
    dialog.notice(&preview)?;
    dialog.approve(&format!("Approve this exact Uke storage layout?\n\n{preview}"))?;
    let plan_id = plan["sha256"].as_str().and_then(|value| value.get(..12)).ok_or("Missing approved layout digest")?;
    let approvals = if plan["data_loss"] == true {
        let phrase = format!("ERASE {plan_id}");
        let answer = dialog.input(&format!("FINAL DATA LOSS APPROVAL\n\nThe approved policy permanently erases the volumes listed in the plan.\nType exactly: {phrase}"), "")?;
        if answer != phrase { return Err("Second approval did not match the exact layout".into()); }
        2
    } else { 1 };
    dialog.notice(&instructions(&plan))?;
    let consent = records::save_sealed(&job_dir, "consent.json", json!({"schema": worker::CONSENT,
        "plan_sha256": plan["sha256"], "approvals": approvals, "boot_id_sha256": worker::boot_id()?,
        "expires_ms": worker::boot_ms()?.checked_add(worker::MAX_AGE).ok_or("Layout consent expiry overflow")?, "journal": plan["journal"]}))?;
    let digest = consent["sha256"].as_str().ok_or("Missing sealed consent digest")?;
    power()?;
    let unit = format!("--unit=uke-layout-{plan_id}");
    let inhibit = native_tool("systemd-inhibit").ok_or("Required native systemd-inhibit is unavailable")?;
    let args = ["--collect", "--wait", "--property=Type=exec", "--property=UMask=0077", "--property=NoNewPrivileges=yes",
        "--property=SendSIGKILL=no", "--property=KillMode=process", "--property=TimeoutStopSec=infinity", "--property=OOMScoreAdjust=-1000", "--"];
    let child = ["--what=shutdown:sleep", "--mode=block", "--who=uke-control", "--why=Complete confirmed userdata layout operation",
        "/usr/libexec/uke-control/layout-manager", if offline { "--prepare" } else { "--worker" }];
    let command = [OsStr::new(&unit)].into_iter().chain(args.iter().map(OsStr::new)).chain([inhibit.as_os_str()])
        .chain(child.iter().map(OsStr::new)).chain([job.as_os_str(), OsStr::new(digest)]).collect::<Vec<_>>();
    let stdout = executor::utility("systemd-run", &command, None)?;
    print!("{}", String::from_utf8_lossy(&stdout));
    if offline {
        shutdown::matches_pending(&plan)?;
        if let Err(error) = executor::utility("systemctl", &[OsStr::new("--check-inhibitors=yes"), OsStr::new("reboot")], None) {
            shutdown::withdraw(&plan)?;
            return Err(error.into());
        }
    } else {
        let completed = records::load_state(&job_dir)?;
        if completed["plan_sha256"] != plan["sha256"] || completed["completed"] != true { return Err("Worker did not verify this exact layout".into()); }
        println!("{}\nJournal: {}", instructions(&plan), job.display());
        if fastboot { executor::utility("systemctl", &[OsStr::new("--check-inhibitors=yes"), OsStr::new("reboot"), OsStr::new("bootloader")], None)?; }
    }
    Ok(())
}

pub(super) fn run(single: bool, dry_run: bool) -> Result<(), String> {
    match prepare(single, dry_run) {
        Ok(()) => Ok(()),
        Err(Outcome::Cancelled) => { println!("Cancelled. No new storage operation was authorized."); Ok(()) }
        Err(Outcome::Refused(error)) => Err(error),
    }
}
