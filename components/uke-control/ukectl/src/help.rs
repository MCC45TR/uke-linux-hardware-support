// SPDX-License-Identifier: MIT

use crate::output;
use std::fmt::Write as _;

const GROUPS: &[(&str, &str, &str)] = &[
    ("set-slot","Select a verified existing kernel for the next boot", "set-slot a|b|next [--dry-run]\n\nnext means the other slot relative to the running slot.\nThe terminal shows both slots and the reviewed target kernel.\nA change requires administrator access and an exact SLOT A or SLOT B confirmation.\nThe boot owner validates the installed kernel, rollback and metadata; no boot image is rewritten.\nThis selects the next boot only. It never requests reboot or bypasses boot-health approval.\nUse update status for running/selected slots and kernel approval."),
    ("set","Set the kernel rollback policy (root required)", "set rollback-enforced\nset rollback-permissive\nset rollback-off\n\nDefault enforced: qualify health and return to the accepted kernel on failure.\nPermissive: observe health and retain a failed, unaccepted trial without automatic fallback.\nOff: skip automatic acceptance and fallback. Intended for development.\nImage, package and slot-write checks remain enabled. No command reboots."),
    ("rollback","Read the saved kernel rollback policy", "rollback status\n\nMissing configuration defaults to enforced. Use --json for structured output."),
    ("tui","Bilingual native terminal interface with guided parameters", "tui [--language tr|en] [--read-only] [--no-color] [--start CATEGORY|ACTION] [--fixture FILE]\n\nOpen the built-in interface in an interactive UTF-8 terminal. F1 opens full help.\nRun as the session user; privileged actions authorize only their validated command.\nFixture mode executes no commands. Read-only mode also disables receipt writes."),
    ("actions","Shared frontend catalog and validated plans (metadata only)", "actions\nactions describe ID\nactions plan ID KEY=VALUE...\n\nUse --json for versioned bilingual metadata and exact argv plans.\nThese commands do not query hardware, execute plans or authorize changes."),
    ("status","Device overview", "status"),
    ("wifi","Create a concurrent Wi-Fi hotspot profile for NetworkManager", "wifi hotspot-profile STATION AP_INTERFACE SSID\n\nExports a WPA3-SAE NetworkManager keyfile for a separate AP interface on the station channel.\nImport the keyfile and provide the password interactively at activation. The export does not activate an interface.\nThe kernel and NetworkManager check channel and beacon compatibility at activation."),
    ("microphone","Internal array status and saved channel preference", "microphone status|list\nmicrophone select auto|uke-amic1|uke-amic3|uke-amic4|uke-amic5\nmicrophone processing status\n\nManual selection affects new implicit mono/stereo streams. Explicit targets and raw four-channel capture remain available.\nAutomatic camera/orientation profiles and audio effects require separate qualification."),
    ("overview","Read-only component snapshots and private snapshot files", "overview [battery|charge|display|usb|desktop|hardware|sensors|audio|camera|nfc|sleep|storage|updates|recovery|workload]\noverview save FILE [COMPONENT]\noverview --fixture FILE\n\nSnapshots separate observations from physical acceptance. Fixture mode performs no queries."),
    ("capabilities","Discover the versioned read-only interface", "capabilities\n\nStatic command metadata does not qualify hardware controls."),
    ("complete","Print command or global-option completion candidates", "complete [PREFIX]\n\nOne candidate per line; --json returns the versioned completion object."),
    ("compare","Compare two local overview snapshots", "compare BEFORE AFTER\n\nMissing data stays distinct from an unchanged value. Correlation does not establish cause."),
    ("support","Create a reviewed public summary from a private snapshot", "support export SNAPSHOT NEW-FILE\n\nExports only fixed device-family/application metadata and component availability. No upload is performed."),
    ("roots","Read-only root candidate discovery and mounted-root inspection", "roots list\nroots inspect PARTUUID\n\nDoes not mount, repair or execute a target. Inspection requires one verified current mount."),
    ("battery","Battery readings, pack health, cells and charging protocol", "battery status\nbattery health\nbattery cells\nbattery protocol\nbattery pen\nbattery pen-dock\n\nReuses uke-battery and uke-charge-control. Reports unavailable values explicitly.\nPack health, vendor SOH and calculated retention are separate observations.\nIndividual cell health requires individual cell measurements; it is not inferred.\nA reported USB class is not a negotiated PD revision or a verified QC/MI session.\nPen dock reads privileged raw values from an explicitly enabled kernel provider."),
    ("nfc","Linux NFC controller and radio permission", "nfc status\nnfc on|off\n\nOn/off changes only a unique NFC controller's rfkill permission and requires root.\nIt does not start tag polling or provide card emulation.\nA passive tap-to-share feature does not establish a controllable Linux reader."),
    ("channel","COPR channel selection and explicit version synchronization", "channel status\nchannel set stable|test|unstable [--dry-run] [--yes]\nchannel sync [--dry-run] [--yes]\n\nset preserves newer installed packages, unavailable extras and kernel version locks.\nsync explicitly reconciles exact target versions and can downgrade packages."),
    ("update","Update packages or inspect kernel and A/B boot status", "update [--check] [--yes]\nupdate status [--json]\nupdate health [current|previous] [--json]\n\nHealth shows observed kernel and initramfs milestones, root handoff, health outcomes and retained panic evidence. Use sudo for system journal access.\nStatus reads the current slot, both stored kernels, next boot selection and kernel approval.\nUpdates never downgrade installed packages. Unavailable channel extras and kernel version locks are retained.\nUse channel sync explicitly for exact target versions."),
    ("io-budget","Run a background command or copy a file with a storage I/O budget", "io-budget copy [--limits READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS] -- SOURCE NEW-FILE\nio-budget run -- COMMAND [ARGUMENTS...]\nio-budget run --device /dev/DEVICE -- COMMAND [ARGUMENTS...]\nio-budget run --path FILE_OR_DIRECTORY -- COMMAND [ARGUMENTS...]\nio-budget run [--device /dev/DEVICE | --path FILE_OR_DIRECTORY] --limits READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS -- COMMAND [ARGUMENTS...]\nio-budget run --device-limits /dev/DEVICE READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS [--device-limits ...] -- COMMAND [ARGUMENTS...]\nio-budget run --path-limits FILE_OR_DIRECTORY READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS [--path-limits ... | --device-limits ...] -- COMMAND [ARGUMENTS...]\n\nThe device backing the root filesystem has a shared cap of 64 MB/s and 2048 IOPS for reads, and 32 MB/s and 1024 IOPS for writes.\nUse --limits with positive whole numbers to add a cap for this command and its subprocesses. Bandwidth uses decimal MB/s.\nUse --device to set the command budget on a whole physical disk.\nAn existing file or directory selects the whole disk backing its filesystem at launch. Repeat --device-limits or --path-limits for up to eight distinct disks with separate budgets.\nCopies apply the requested limits to the disks backing both paths, with one budget when they share a disk. The destination must be new and its filesystem must support unnamed temporary files.\nUse your normal account for builds and copies. Run the launcher with sudo for package transactions.\nA new user manager may be needed after installation if I/O delegation has not taken effect."),
    ("swap","Swap status and saved policy", "swap status\nswap set half|full|MiB\nswap apply"),
    ("cpu-boost","Apply a short CPU utilization hint to an application", "cpu-boost run PERCENT MILLISECONDS -- COMMAND [ARGUMENTS...]\n\nUse 5–40 percent for 100–5000 milliseconds. Applies to a newly launched desktop application and its children in a temporary user service. Keep the application in the foreground of that service. Threads briefly pause while the inherited hint is released."),
    ("pm-qos","Temporarily limit CPU idle latency during a workload", "pm-qos status\npm-qos hold PID LIMIT_US MILLISECONDS\n\nPass a process owned by the invoking user. Hold requires administrator access and accepts 50–2000 microseconds for 100–5000 milliseconds. The request affects the kernel CPU idle latency aggregate until the process exits or the duration ends."),
    ("thp","Select anonymous large pages for an application", "thp status\nthp set-size SIZE_KIB madvise|never\nthp run advised|off -- COMMAND [ARGUMENTS...]\n\nRun advised restricts THP to the ranges that the application advises. Off disables THP in the application and its children.\nSet-size requires root and changes a single supported sub-PMD size until reboot. Use madvise to make that size eligible for applications that advise THP.\nUse --json with status or set-size."),
    ("inventory","Partition and filesystem inventory", "inventory [--refresh]"),
    ("charge","Charging status, qualification and guarded requests", "charge status\ncharge capabilities|admission|protocols|protocol-inspect|settings|protection|protection-status\ncharge protocol-inspect mi-fc2\ncharge modes\ncharge plan firmware|charge80|hold60-70|hold70-80|hold80-90|hold90-100|slow|automatic\ncharge plan temporary-full MINUTES\ncharge mode firmware|charge80|hold60-70|hold70-80|hold80-90|hold90-100|slow|automatic\ncharge review /ABSOLUTE/REVIEW_FILE\ncharge restore-current\ncharge limit PERCENT\ncharge thresholds START END\ncharge night on|off\ncharge night-schedule on|off [HH:MM]\ncharge night-status\ncharge enable-cap80|apply-cap80|apply-cap80-online|moisture-enable\ncharge notifications\n\nReview installs expiring operator evidence; it does not start charging control.\nRestore-current uses the reviewed positive FCC value and is not a factory reset."),
    ("usb","USB topology, roles and per-device power policy", "usb status\nusb watch [SECONDS]\nusb pen-share /dev/input/eventN\nusb webcam on|off [--json]\nusb maintenance on|off [--json]\nusb role host|device\nusb power DEVICE performance|auto\nusb transition status|recover\nusb host-policy status|block-new|restore usbN\n\nConnect Uke in device mode and use root to configure USB webcam output. Use the returned gadget and device with video usb-webcam to select a source. USB maintenance exports CDC-NCM networking and requests the authenticated ACM login. Addressing and SSH follow the system network policy. Recovery requires root and stable, unused Uke role readbacks. Unknown legacy records are preserved for review. Host policy block-new and restore require root. Use one USB policy manager per hub. Restore the saved default before reconnecting devices denied while blocking was enabled."),
    ("cec","HDMI-CEC status and TV control", "cec status /dev/cecN\ncec power-status /dev/cecN\ncec tv-name /dev/cecN\ncec audio-status /dev/cecN\ncec source-status /dev/cecN\ncec wake /dev/cecN\ncec active-source /dev/cecN\ncec standby /dev/cecN\n\nUse an adapter with a configured playback role and a valid HDMI route. power-status and tv-name query the TV. audio-status reads mute and volume from the HDMI audio system. A null volume means the receiver reported it as unknown. source-status reads the active source reported on the bus. Active-source announces this adapter as the source. Wake, active-source and standby report message delivery."),
    ("cdc","Manual USB serial export", "cdc on|off [--persistent]"),
    ("ethernet","Ethernet capabilities, link profiles and runtime power", "ethernet status IFACE\nethernet profile IFACE auto|1000-full|100-full|10-full\nethernet autosuspend IFACE SECONDS"),
    ("display","Display stream, lane profiles and VRR minimum", "display cvt-rb3 WIDTH HEIGHT HZ [VBLANK_US [EXTRA_HBLANK]]\ndisplay bits\ndisplay profiles\ndisplay plan [8|10] [--without CONNECTOR_ID ...]\ndisplay profile usb3-display|display4\ndisplay lane-limit 1|2|4\ndisplay compression [auto|on|off]\ndisplay vrr-min [status|configured]\ndisplay vrr-min set HZ\ndisplay sensor\ndisplay content-refresh idle|restore\ndisplay content-refresh [--input-grace SECONDS] play FILE...\ndisplay content-refresh [--input-grace SECONDS] follow SOCKET [SOCKET...]  (up to four private Fedora mpv sockets)\n\nEach --without omits a connector ID from the budget calculation. IDs are listed in the current display plan.\n\nIf several players are fullscreen on the internal display, the uniquely focused player selects the cadence. Pausing it releases its video cadence. With input grace, the original refresh rate stays active during input and video cadence resumes after 1 to 120 quiet seconds. Requires Wayland idle notification version 2.\n\nCompression auto requires driver interface 2. Live requests are handled by DRM; policy readback is not physical validation."),
    ("video","Iris recording, SDR conversion and USB webcam", "video iris-record NEW_FILE.mkv [--codec h264|hevc] [--camera CAMERA_ID] [--audio-source PIPEWIRE_SERIAL] [--rtp-port PORT | --ts-port PORT] [--rotate 0|90|180|270] [--mirror horizontal|vertical|both] [--cyclic-refresh FRAMES] [--temporal-layers COUNT] [--layer-control-fd FD]\nvideo hdr-to-sdr INPUT NEW_OUTPUT.mkv|NEW_OUTPUT.webm\nvideo hdr-to-sdr INPUT NEW_OUTPUT.mkv --iris-h264 BITRATE_KBPS\nvideo usb-webcam GADGET /dev/videoN (--test-pattern | --camera CAMERA_ID | --screen)\n\nChoose an output or window through the desktop portal, or use cam -l to find a camera ID for 720p SDR capture. For audio, pass the object.serial of the chosen PipeWire source from wpctl inspect SOURCE_ID. The default is H.264. Use --codec hevc for 8-bit HEVC Main SDR recording. --rtp-port streams the selected codec on 127.0.0.1 with RTP payload type 96 and a 90000 Hz clock. --ts-port sends the same encoded video and selected Opus audio on udp://127.0.0.1:PORT while writing the MKV. Use --cyclic-refresh with a positive number of frames to refresh the Iris picture gradually. HEVC supports 2 to 6 initial temporal layers and live count requests through an inherited pipe. Tone mapping uses Fedora ffmpeg-free for local 10-bit BT.2020 PQ or HLG video. MKV copies audio and WebM encodes Opus. The --iris-h264 option uses the hardware encoder for MKV. The webcam uses an already bound 320×240 YUY2 5 fps UVC profile. --screen opens the desktop sharing dialog to select one monitor or window. Ctrl-C stops the session."),
    ("audio","Monitor a selected PipeWire source on a selected sink", "audio monitor SOURCE_SERIAL SINK_SERIAL [--latency-ms 5..100] [--gain-percent 0..100]\n\nUse wpctl status and wpctl inspect ID to find each node's object.serial. Defaults request 20 ms graph latency at 25% of the input sample amplitude. Ctrl-C stops monitoring."),
    ("desktop","Original desktop interfaces and KDE policies", "desktop status\ndesktop plasma\ndesktop rotation on|off|tablet\ndesktop brightness on|off\ndesktop brightness-curve status|queue-oss|queue-restore|cancel\n\nUse tablet to rotate the built-in display only while KWin detects tablet mode.\nCurve requests apply before the next fresh Plasma session. Existing layout and other output preferences are preserved."),
    ("hardware","Cached chipset, audio, media and input paths", "hardware status\nhardware variant --json\nhardware runtime-pm BUS DEVICE [MILLISECONDS] --json\nhardware ufs-health --json\nhardware ufs-health sample MILLISECONDS --json\n\nVariant reports recognized board, product, panel and kernel-visible UFS capacity. Runtime PM reads cached state. A 100 to 5000 millisecond sample includes residency deltas and transition evidence from the two readings. UFS health reads flash wear ranges, WriteBooster, and background operations on demand. UFS sampling compares cached error counters over 100 to 5000 milliseconds and identifies missing or decreased counters."),
    ("firmware","Remote processor and SCMI diagnostics", "firmware status\nfirmware cdsp-probe\n\ncdsp-probe queries the running Uke CDSP through FastRPC and requires root."),
    ("wake","Driver wake permissions", "wake status [SOURCE]\nwake set SOURCE on|off\nwake apply\n\nStatus lists available source names, including supported usb-device-PORT, lid-open and double-tap.\nSaved choices override supported USB, Bluetooth, lid and gesture wake defaults.\nPermission readback is not physical wake validation."),
    ("flashlight","Torch on/off and requested brightness", "flashlight status\nflashlight on|off\nflashlight set 1..100\n\nThe retained 20 mA limit provides two lit steps: 1–99 requests use 50%; 100 uses 100%.\nCLI zero also means off. On restores the in-service request, default 100.\nAn active local user may request changes without sudo."),
    ("led","Kernel notification LED requests", "led status\nled auto\nled test\nled set '#RRGGBB' [0..100]\n\nTest requests one ten-second color transition. Auto restores kernel policy.\nAn active local user may request changes without sudo."),
    ("sensors","Exported sensor channels and live readings", "sensors [list|switches] [-n SECONDS] [--count=N] [--once]\nsensors inventory\nsensors sample SOURCE [-n SECONDS] [--count=N] [--once]\n\nInventory lists exported kernel channels without sampling. Sample reads the named inventory source. Switches reads kernel input switch state.\nDefault: one snapshot. -n5 also repeats every five seconds. Ctrl-C stops.\n--json emits one JSON object per sample; polling time is not acquisition time."),
    ("diagnostics","Inspect boot events or collect a private log", "diagnostics all|TOPIC\ndiagnostics boot-events --json\n\nBoot events emits recent kernel event counts and monotonic ranges on stdout.\nTopics: all system hardware kernel boot packages services wifi bluetooth\n        sensors sleep power usb display audio input camera storage firmware security\n\nTopic collection writes uke-diagnostic-TOPIC.log with mode 0600.\nExisting files are never overwritten. Logs can contain private identifiers; review before sharing."),
    ("report","Collect and inspect a private report bundle", "report\nreport show DIRECTORY [--json]\nreport compare BEFORE AFTER [--json]\nreport github DIRECTORY OWNER/REPOSITORY\n\nShow selected fields, collection timing, component outcomes, and UFS health from one completed local report. Older reports may have gaps.\nCompare two completed local report directories from the same device. The comparison reads selected graphics, USB, external display and UFS fields. UFS and USB error totals are snapshots. Collection outcomes show regressions, recoveries and missing records. UFS reports do not retain a shared driver counter epoch.\nThe GitHub command publishes only the generated anonymous summary."),
    ("resize","Check or prepare offline system filesystem growth", "resize system --check\nresize system\n\nThe second form requires interactive confirmation and may request a normal reboot.\n--json is supported with --check only."),
    ("singleboot","Restore the proven userdata allocation", "singleboot [--dry-run]\nsingleboot status\n\nRoot and an interactive terminal are required. Original GPT and ownership proof protect OEM partitions.\n--dry-run creates a private metadata journal only; it never prepares a reboot or disk write.\n--json is supported for status only."),
    ("multiboot","Allocate volumes after userdata in its original extent", "multiboot [--dry-run]\nmultiboot status\n\nRoot and a mouse-capable dialog terminal wizard are required.\nErasing userdata or existing project volumes requires two plan-bound approvals.\nKeep a separate file backup and a durable external ext4/XFS metadata journal.\n--json is supported for status only."),
    ("test","Uke development diagnostics", "test display [SECONDS] [--csv]\ntest cadence [MAXIMUM-FPS] [--csv]\ntest touch /dev/input/eventN SECONDS\ntest sensors [SECONDS]\ntest desktop|hardware\ntest discover [all|DATATYPE]\ntest sample DATATYPE\n\n--json is supported for desktop and hardware snapshots. Numeric data is not physical acceptance."),
    ("verify-root-capacity", "Verify the mounted ext4 userdata capacity", "verify-root-capacity\n\nThis read-only check requires root and a verified Uke userdata installation."),
];

pub fn knows(command: &str) -> bool {
    GROUPS.iter().any(|(name, _, _)| *name == command)
}

pub fn commands() -> impl Iterator<Item = &'static str> {
    GROUPS.iter().map(|(name, _, _)| *name)
}

pub fn render(group: &str) -> Result<String, String> {
    let mut text = String::from("Usage: uke-control ");
    if group.is_empty() {
        text.push_str("[OPTIONS] COMMAND [ARGUMENTS]\n\nUke device settings and diagnostics.\n\nCommands:\n");
        for (name, summary, _) in GROUPS {
            writeln!(text, "  {name:<14}{summary}").unwrap();
        }
        text.push_str("\nRun 'uke-control COMMAND --help' for command syntax.\n");
    } else {
        let entry = GROUPS.iter().find(|(name, _, _)| *name == group).ok_or_else(|| {
            format!("unknown command '{}'; see 'uke-control --help'", output::human_error(group))
        })?;
        let mut syntax = true;
        for (index, line) in entry.2.lines().enumerate() {
            if line.is_empty() {
                syntax = false;
            }
            if syntax && index != 0 {
                text.push_str("       uke-control ");
            }
            writeln!(text, "{line}").unwrap();
        }
    }
    text.push_str("\nOptions:\n  -h, --help    Show help without running a device operation\n  --version     Show version\n");
    if !matches!(group, "set-slot" | "io-budget" | "cpu-boost" | "audio") {
        text.push_str("  --json        Machine-readable output; explicit even when redirected\n");
    }
    text.push('\n');
    if matches!(group, "" | "channel" | "update") {
        text.push_str("Package changes require root. With --json, use --dry-run/--check or explicit --yes.\n");
    }
    text.push_str("Hardware changes retain their existing privilege and qualification checks.\nExit status: 0 success; 64 command usage; other nonzero values report operation failure.\n");
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_scoped_help_and_machine_readable_option_advertising() {
        let global = render("").unwrap();
        assert!(global.contains("Package changes require root"));
        assert!(global.contains("\n  rollback"));
        let slot = render("set-slot").unwrap();
        assert!(slot.starts_with("Usage: uke-control set-slot a|b|next [--dry-run]\n"));
        assert!(!slot.contains("Machine-readable output"));
        let charge = render("charge").unwrap();
        assert!(charge.contains("       uke-control charge plan temporary-full MINUTES"));
        assert!(charge.contains("hold60-70|hold70-80|hold80-90|hold90-100"));
        assert!(render("unknown").is_err());
    }
}
