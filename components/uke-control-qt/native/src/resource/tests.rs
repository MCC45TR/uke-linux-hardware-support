// SPDX-License-Identifier: MIT

use super::*;
use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let instance = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("uke-qt-resource-{}-{instance}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn put(&self, name: &str, value: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reads_typed_resource_settings_and_refuses_invalid_values() {
    let fixture = Fixture::new();
    let proc = fixture.0.join("proc");
    let sys = fixture.0.join("sys");
    let roots = Roots { proc: &proc, sys: &sys };
    fixture.put("proc/sys/vm/swappiness", "60\n");
    let swap = setting("memory.swappiness", roots);
    assert_eq!(swap["value"], "60");
    assert_eq!(refusal(&swap, "200"), "");
    for bad in ["201", "060", "+60", "-1", "1\n2", "60\0"] {
        assert_eq!(refusal(&swap, bad), "outside_limits");
    }
    assert_eq!(setting("memory.swappiness\0", roots), json!({}));
    assert_eq!(setting("memory.mglru", roots)["status"], "not-exported");
    fixture.put("sys/kernel/mm/lru_gen/enabled", "0x0007\n");
    assert_eq!(setting("memory.mglru", roots)["value"], "7");
    fixture.put("sys/kernel/mm/transparent_hugepage/enabled", "always [madvise] never\n");
    let hugepage = setting("memory.thp", roots);
    assert_eq!(hugepage["value"], "madvise");
    assert_eq!(refusal(&hugepage, "never"), "");
    assert_eq!(refusal(&hugepage, "never\0"), "choice_not_advertised");
    let policy = "sys/devices/system/cpu/cpufreq/policy0";
    fixture.put(&format!("{policy}/scaling_governor"), "ondemand\n");
    fixture.put(&format!("{policy}/ondemand/up_threshold"), "80\n");
    let governor = setting("cpu.policy0.up_threshold", roots);
    assert_eq!(governor["value"], "80");
    assert_eq!(governor["unit"], "%");
    assert_eq!(refusal(&governor, "0"), "outside_limits");
    assert_eq!(setting("cpu.policy0.freq_step", roots), json!({}));
    assert_eq!(setting("cpu.policy00/../policy0.up_threshold", roots), json!({}));
}

#[test]
fn resolves_the_parent_queue_and_refuses_multiple_or_foreign_slaves() {
    let fixture = Fixture::new();
    let proc = fixture.0.join("proc");
    let sys = fixture.0.join("sys");
    let roots = Roots { proc: &proc, sys: &sys };
    fixture.put("proc/uke-test-root-device", "sda32\n");
    fixture.put("sys/devices/ufs/sda/sda32/partition", "32\n");
    fixture.put("sys/devices/ufs/sda/queue/read_ahead_kb", "1024\n");
    fs::create_dir_all(sys.join("class/block")).unwrap();
    symlink(sys.join("devices/ufs/sda/sda32"), sys.join("class/block/sda32")).unwrap();
    assert_eq!(queue(roots), Some(sys.join("devices/ufs/sda")));
    let readahead = setting("storage.read-ahead", roots);
    assert_eq!(readahead["path"], sys.join("devices/ufs/sda/queue/read_ahead_kb").to_str().unwrap());
    assert_eq!(refusal(&readahead, "3"), "alignment_required");
    assert_eq!(refusal(&readahead, "4"), "");
    let slaves = sys.join("devices/ufs/sda/slaves");
    fs::create_dir(&slaves).unwrap();
    let outside = fixture.0.join("foreign");
    fs::create_dir_all(outside.join("queue")).unwrap();
    symlink(outside, slaves.join("sdb")).unwrap();
    assert_eq!(queue(roots), None);
    fs::create_dir_all(sys.join("devices/ufs/sdc/queue")).unwrap();
    symlink(sys.join("devices/ufs/sdc"), slaves.join("sdc")).unwrap();
    assert_eq!(queue(roots), None);
}

#[test]
fn respects_the_root_mount_and_counter_generation_changes() {
    assert_eq!(root_device(concat!(
        "24 20 8:32 / / rw - ext4 /dev/sda32 rw\n",
        "25 24 0:1 / /proc rw - proc proc rw\n",
    )), Some("/dev/sda32"));
    let a = json!({"disk":{"value":100,"scale":0.5}});
    let b = json!({"disk":{"value":140,"scale":0.5}});
    assert_eq!(rates(&a, &b, 2.0)["disk"], 10.0);
    assert_eq!(rates(&b, &a, 2.0)["disk"], Value::Null);
    assert_eq!(rates(&a, &b, 31.0)["disk"], Value::Null);
    let b = json!({"disk":{"value":140,"scale":0.5,"generation":"replacement"}});
    assert_eq!(rates(&a, &b, 2.0)["disk"], Value::Null);
}

#[test]
fn keeps_memory_and_storage_observations_in_the_existing_report() {
    let fixture = Fixture::new();
    let proc = fixture.0.join("proc");
    let sys = fixture.0.join("sys");
    let roots = Roots { proc: &proc, sys: &sys };
    fixture.put("proc/meminfo", "MemTotal: 8192000 kB\nMemAvailable: 4096000 kB\nSwapTotal: NaN kB\n");
    fixture.put("proc/pressure/memory", "some avg10=2.50 avg60=1.0 avg300=0.0 total=5000\n");
    fixture.put("proc/pressure/io", "unrecognized observation\n");
    fixture.put("proc/vmstat", "pgmajfault 10\npswpout 20\npgfault 9007199254740992\n");
    fixture.put("proc/swaps", "Filename Type Size Used Priority\n/dev/zram0 partition 4096 1024 100\n");
    fixture.put("sys/block/zram0/mm_stat", "4096 1024 2048 0 0\n");
    fixture.put("proc/uke-test-root-device", "sda32\n");
    fixture.put("sys/devices/ufs/sda/sda32/partition", "32\n");
    fixture.put("sys/devices/ufs/sda/queue/logical_block_size", "4096\n");
    fixture.put("sys/devices/ufs/sda/stat", "10 0 2048 50 20 0 4096 100 0 40 100\n");
    fs::create_dir_all(sys.join("class/block")).unwrap();
    symlink(sys.join("devices/ufs/sda/sda32"), sys.join("class/block/sda32")).unwrap();

    let report = observe::snapshot("manager-overview", roots);
    assert_eq!(report["metrics"]["memory/used"], 4000.0);
    assert_eq!(report["metrics"]["psi/memory/some"], 2.5);
    assert_eq!(report["counters"]["vm/pswpout"]["value"], 20.0);
    assert_eq!(report["counters"]["stall/memory/some"]["scale"], 0.0001);
    assert_eq!(report["counters"]["io/read"], json!({"value": 2048.0, "scale": 1.0 / 2048.0}));
    assert_eq!(report["metrics"]["memory/swap"], Value::Null);
    assert_eq!(report["counters"]["vm/pgfault"], Value::Null);
    let sections = report["sections"].as_array().unwrap();
    assert_eq!(sections.iter().take(6).map(|section| section["title"].as_str().unwrap()).collect::<Vec<_>>(),
        ["Memory", "memory pressure", "Active swap backends", "zram0", "io pressure", "Root filesystem I/O"]);
    assert_eq!(sections[3]["rows"][4]["value"], "2048 bytes");
    assert_eq!(sections[4]["rows"][0]["status"], "invalid-value");
    assert_eq!(sections[5]["rows"][2]["value"], "4096");
    assert_eq!(observe::snapshot("unrecognized", roots)["sections"], json!([]));
}

#[test]
fn keeps_cpu_residency_and_provider_controls_in_the_existing_report() {
    let fixture = Fixture::new();
    let proc = fixture.0.join("proc");
    let sys = fixture.0.join("sys");
    let roots = Roots { proc: &proc, sys: &sys };
    let cpu = "sys/devices/system/cpu";
    let policy = format!("{cpu}/cpufreq/policy0");
    fixture.put(&format!("{policy}/stats/time_in_state"), "300000 20\n900000 80\n1200000 invalid\n");
    fixture.put(&format!("{policy}/scaling_governor"), "ondemand\n");
    fixture.put(&format!("{policy}/ondemand/up_threshold"), "80\n");
    fixture.put(&format!("{cpu}/cpu0/cpuidle/state0/name"), "WFI\n");
    fixture.put(&format!("{cpu}/cpu0/cpuidle/state0/time"), "64\n");
    fixture.put("proc/pressure/cpu", "some avg10=3.50 total=3000\n");
    let report = observe::snapshot("cpu", roots);
    assert_eq!(report["metrics"]["psi/cpu/some"], 3.5);
    assert_eq!(report["sections"][2]["rows"][2]["value"], "20.0 % since statistics reset");
    assert_eq!(report["sections"][2]["rows"][3]["value"], "80.0 % since statistics reset");
    assert_eq!(report["sections"][3]["rows"][0]["title"], "cpu0 / WFI");
    assert!(report["sections"][3]["rows"][0]["value"].as_str().unwrap().contains("residency 64 µs"));
    let controls = report["controls"].as_array().unwrap();
    assert_eq!(controls.len(), 2);
    assert_eq!(controls[1]["id"], "cpu.policy0.up_threshold");
    assert_eq!(controls[1]["value"], "80");
}

#[test]
fn keeps_gpu_provider_selection_and_deduplicates_drm_client_counters() {
    let fixture = Fixture::new();
    let proc = fixture.0.join("proc");
    let sys = fixture.0.join("sys");
    let roots = Roots { proc: &proc, sys: &sys };
    fs::create_dir_all(sys.join("drivers/adreno")).unwrap();
    fixture.put("sys/class/devfreq/first/device/power/runtime_status", "suspended\n");
    fixture.put("sys/class/devfreq/second/device/power/runtime_status", "active\n");
    symlink(sys.join("drivers/adreno"), sys.join("class/devfreq/first/device/driver")).unwrap();
    fixture.put("proc/15/comm", "fixture-app\n");
    fs::create_dir_all(proc.join("15/fd")).unwrap();
    for (fd, target, id) in [("3", "/dev/dri/renderD128", 8), ("4", "/dev/dri/renderD128", 8),
        ("5", "/dev/dri-other/renderD128", 23), ("6", "/dev/dri/../other", 24)]
    {
        symlink(target, proc.join("15/fd").join(fd)).unwrap();
        fixture.put(&format!("proc/15/fdinfo/{fd}"), &format!("drm-client-id:\t{id}\ndrm-memory-vram:\t48 KiB\ndrm-engine-gfx:\t100000000 ns\n"));
    }
    let report = observe::snapshot("gpu", roots);
    assert_eq!(report["sections"][0]["rows"][0]["value"], "suspended");
    assert_eq!(report["sections"][1]["title"], "Application GPU activity");
    assert_eq!(report["sections"][1]["rows"].as_array().unwrap().len(), 1);
    assert_eq!(report["sections"][1]["rows"][0]["title"], "fixture-app (15)");
    assert_eq!(report["counters"].as_object().unwrap().len(), 1);
    assert_eq!(report["counters"]["drm/15/8/drm-engine-gfx"]["value"], 100000000.0);
    assert_eq!(report["charts"][0]["unit"], "% of one engine");
    assert!(observe::snapshot("manager-overview", roots)["counters"]["drm/15/8/drm-engine-gfx"].is_null());
}

#[test]
fn keeps_thermal_limits_signed_battery_values_and_capabilities_read_only() {
    let fixture = Fixture::new();
    let proc = fixture.0.join("proc");
    let sys = fixture.0.join("sys");
    let roots = Roots { proc: &proc, sys: &sys };
    fixture.put("sys/class/thermal/thermal_zone0/type", "cpu-0\n");
    fixture.put("sys/class/thermal/thermal_zone0/temp", "41800\n");
    fixture.put("sys/class/thermal/thermal_zone0/trip_point_0_type", "passive\n");
    fixture.put("sys/class/thermal/thermal_zone0/trip_point_0_temp", "59500\n");
    fixture.put("sys/class/thermal/thermal_zone1/type", "cpuss-soc\n");
    fixture.put("sys/class/thermal/thermal_zone1/temp", "46000\n");
    fixture.put("sys/class/thermal/thermal_zone2/type", "cpu-0\n");
    fixture.put("sys/class/thermal/thermal_zone2/temp", "99000\n");
    fixture.put("sys/class/power_supply/battery/type", "Battery\n");
    fixture.put("sys/class/power_supply/battery/power_now", "-1500000\n");
    fixture.put("sys/class/power_supply/battery/current_now", "-210000\n");
    fixture.put("proc/uke-test-config", "CONFIG_CFS_BANDWIDTH=y\nCONFIG_ZRAM=m\nCONFIG_DAMON=n\n");
    let thermal = observe::snapshot("thermal", roots);
    assert_eq!(thermal["metrics"]["thermal/CPU die"], 46.0);
    assert_eq!(thermal["metrics"]["battery/power"], -1.5);
    assert_eq!(thermal["metrics"]["battery/current"], -210.0);
    assert_eq!(thermal["sections"][1]["rows"][0]["value"], "59.5 °C (informational)");
    assert!(thermal["controls"].as_array().unwrap().is_empty());
    let profiles = observe::snapshot("profiles", roots);
    assert_eq!(profiles["sections"][0]["rows"][2]["status"], "available");
    assert_eq!(profiles["sections"][0]["rows"][3]["status"], "module");
    assert_eq!(profiles["sections"][0]["rows"][5]["status"], "kernel-support-missing");
    assert_eq!(profiles["sections"].as_array().unwrap().len(), 2);
}
