# SPDX-License-Identifier: MIT
# Input is private. Select only named metrics and enumerated values.
# Missing fields and counters whose continuity cannot be established are null.
def check(condition): if condition then . else error("invalid receipt") end;
def num:
  if . == null then null
  else check(test("^[0-9]{1,16}$")) | tonumber | check(. <= 9007199254740991)
  end;
def choice($options):
  if . == null then null else . as $v | check(($options | split(" ") | index($v)) != null) end;
def prefix($p):
  with_entries(select(.key | startswith($p)) | .key |= ltrimstr($p));
def fields($names; f):
  . as $data | reduce ($names | split(" ")[]) as $k ({}; .[$k] = ($data[$k] | f));
def map_by($names; f):
  . as $data | reduce ($names | split(" ")[]) as $k ({}; .[$k] = ($data | prefix($k + ".") | f));
def services: "uke-userdata-accept uke-charge-protection uke-kernel-retention uke-ssc-root uke-ssc-sensors uke-adsp-audio uke-recovery-sync uke-control-flashlight upower NetworkManager";
def processes: "kwin locker shell keyboard update protection control moisture dock speaker wireplumber pipewire upower motion sensor fastrpc";
def cgroups: "uke-charge-protection upower uke-control-moisture-notify plasma-kwin_wayland plasma-plasmashell plasma-powerdevil uke-control-display-dock uke-motion-screen uke-ssc-root uke-ssc-sensors uke-adsp-audio";
def domains: "usb display dp gpu iris ufs";
def counters: "cpu.total_ticks cpu.busy_ticks cpu.iowait_ticks cpu.ctxt cpu.intr cpu.processes vm.nr_written vm.pgmajfault vm.pswpin vm.pswpout vm.oom_kill vm.allocstall_normal vm.thp_fault_alloc vm.thp_fault_fallback pressure.cpu.some_us pressure.io.some_us pressure.io.full_us pressure.memory.some_us pressure.memory.full_us pressure.irq.full_us irq.timer irq.ufs irq.wlan_candidate irq.touch_spi irq.display irq.gpi irq.rsc idle.state0_us idle.state1_us idle.state2_us ws.usb.events ws.usb.wakeups ws.battery.events ws.battery.wakeups ws.touch_spi.events ws.touch_spi.wakeups ws.rtc.events ws.rtc.wakeups wlan.rx_bytes wlan.tx_bytes wlan.rx_errors wlan.tx_errors wlan.rx_drop wlan.tx_drop touch.packets touch.errors touch.io_errors touch.recoveries touch.checksum_retries touch.checksum_recovered touch.checksum_second_reads touch.page_reuses touch.page_blocked suspend.success suspend.fail";

def parse:
  check(utf8bytelength <= 262144 and endswith("\ncomplete\t1\n")) |
  split("\n")[:-1] |
  check(length < 5000 and (.[0] == "schema\t1" or .[0] == "schema\t2")) |
  reduce .[] as $line ({};
    ($line | check(test("^[A-Za-z0-9_.-]{1,110}\t[A-Za-z0-9_.+~-]{1,70}$")) | split("\t")) as $pair |
    check(has($pair[0]) | not) | .[$pair[0]] = $pair[1]) |
  check(.kernel | test("^[0-9]{1,2}[.][0-9]{1,3}[.][0-9]{1,3}-[0-9]{1,6}-(unstable|senemos|senemos-development)$")) |
  check(if .schema == "1" then (.boot | test("^[a-f0-9]{16}$"))
        else .guard == "verified" and (has("boot") | not) end) |
  del(.boot) |
  check(.mode == "snapshot" or .mode == "meter") |
  check((.clk_tck | num) > 0 and (.page_size | num) > 0) |
  (if .mode == "meter" then 4 else 1 end) as $n |
  . as $data |
  check(all(keys[]; (startswith("sample.") | not) or
    (test("^sample[.][0123][.]") and (split(".")[1] | tonumber) < $n))) |
  [range($n) as $s | $data | prefix("sample.\($s).")] as $samples |
  check(all($samples[]; (.begin_cs | num) != null and (.end_cs | num) >= (.begin_cs | num))) |
  check(all(range(1;$n); . as $i |
    ($samples[$i].begin_cs | num) - ($samples[$i-1].end_cs | num) >= 1999)) |
  check((.finished_cs | num) >= ($samples[-1].end_cs | num)) |
  .samples = $samples;

# /proc/uptime is CLOCK_BOOTTIME truncated to centiseconds, unlike the
# journal and systemd monotonic timestamps. Each read lies inside its sample.
def span($a; $b):
  ($a.begin_cs | num) as $a0 | ($a.end_cs | num) as $a1 |
  ($b.begin_cs | num) as $b0 | ($b.end_cs | num) as $b1 |
  {min_s: (($b0-$a1-1)/100), midpoint_s: (($b0+$b1-$a0-$a1)/200),
   max_s: (($b1-$a0+1)/100), start_to_start_s: (($b0-$a0)/100)};
def clocks:
  . as $s |
  {begin_cs: (.[0].begin_cs|num), end_cs: (.[-1].end_cs|num),
   samples_cs: map(fields("begin_cs end_cs";num)),
   intervals: [range(1;length) as $i | span($s[$i-1]; $s[$i])],
   elapsed: (if length > 1 then span(.[0]; .[-1]) else null end)};
def delta($k):
  map(.[$k] | num) as $v |
  if length > 1 and all($v[]; . != null) and $v == ($v|sort)
  then $v[-1] - $v[0] else null end;
def deltas($names):
  . as $s | reduce ($names | split(" ")[]) as $k ({}; .[$k] = ($s | delta($k)));
def scale($m): if . != null then . * $m else null end;
def ratio($a;$b): if $a != null and $b > 0 then $a/$b else null end;

def conditions:
  {profile: (.profile | choice("low-power balanced performance quiet cool balanced-performance other")),
   panel:(.panel | choice("On Off Standby Suspend other")),
   battery:(.["battery.status"] | choice("Charging Discharging Full Not_charging other")),
   role:(.["usb.role"] | choice("host device none other")),
   udc:(.["usb.udc"] | choice("not_attached configured addressed suspended powered default other")),
   wakeup:(.["usb.wakeup"] | choice("enabled disabled other")),
   usb_control:(.["usb.control"] | choice("auto on other"))} +
  fields("usb.partners usb.online wlan.links radio.wlan.readable radio.wlan.soft radio.wlan.hard radio.bluetooth.readable radio.bluetooth.soft radio.bluetooth.hard radio.nfc.readable cpu.policy0.max_khz cpu.policy3.max_khz cpu.policy7.max_khz gpu.max_hz proc.kwin.instances proc.locker.instances proc.shell.instances proc.keyboard.instances proc.moisture.instances";num);
def observation:
  {conditions: conditions,
   hardware: fields("cpu.policy0.hardware_max_khz cpu.policy3.hardware_max_khz cpu.policy7.hardware_max_khz";num),
   pm_states: map_by(domains; .state | choice("active suspended suspending resuming unsupported error other")),
   touch: (prefix("touch.")|fields("calibrated ready fault panel_ready suspended irq_enabled gesture_armed";num))} +
  fields("suspend.success suspend.fail proc.unreadable resources.unreadable mem.MemAvailable_kib mem.SwapFree_kib mem.Dirty_kib mem.Writeback_kib mem.SUnreclaim_kib mem.Shmem_kib mem.AnonHugePages_kib";num);

def series($names; f):
  . as $s | reduce ($names|split(" ")[]) as $k ({};
    .[$k] = ($s | map(prefix($k + ".")) | f));
def activity($kind; $hz):
  map(.instances|num) as $n |
  map(.generation|num) as $g |
  (length > 1 and ($n|unique|length)==1 and $n[0]>0) as $same_n |
  ($same_n and ($g|unique|length)==1 and $g[0]>0) as $same |
  {instances: $n, same_generation: $same} +
  if $kind=="proc" then
    {own_ticks: (if $same then delta("own_ticks") else null end),
     waited_ticks: (if $same then delta("waited_ticks") else null end)} |
    . + {own_s: ratio(.own_ticks; $hz), waited_s: ratio(.waited_ticks; $hz)}
  else
    {cpu_us: (if $same then delta("cpu_us") else null end),
     unverified_cpu_us: (if $same_n and all($g[]; .==null) then delta("cpu_us") else null end)}
  end;
def storage:
  {read_bytes: (delta("read_sectors") | scale(512)),
   written_bytes: (delta("written_sectors") | scale(512)), io_ms: delta("io_ms")};
def runtime:
  deltas("active_ms suspended_ms") |
  . + {suspended_fraction: (if .active_ms!=null and .suspended_ms!=null then
          ratio(.suspended_ms;.active_ms+.suspended_ms) else null end)};
def sample_stats($hz):
  deltas(counters) as $d |
  {delta: $d, cpu_busy_pct: ratio(($d["cpu.busy_ticks"]|scale(100));$d["cpu.total_ticks"]),
   pm: series(domains; runtime),
   disk: (map(prefix("ufs."))|series("sda sdb sdc sdd sde sdf"; storage)),
   process: (map(prefix("proc."))|series(processes; activity("proc";$hz))),
   cgroup: (map(prefix("cgroup."))|series(cgroups; activity("cgroup";$hz)))};
def difference($a;$b): if $b>0 and $a>=$b then $a-$b else null end;
def unit:
  fields("LoadState ActiveState SubState Result";
    choice("loaded not-found active inactive running exited dead failed success timeout exit-code signal core-dump start-limit-hit oom-kill condition activating deactivating auto-restart")) +
  fields("NRestarts anon_bytes file_bytes shmem_bytes kernel_bytes";num) +
  {peak_bytes:(.MemoryPeak|num), current_bytes:(.MemoryCurrent|num), cpu_ns:(.CPUUsageNSec|num),
   active_us:(.ActiveEnterTimestampMonotonic|num),
   activation_us:difference((.ActiveEnterTimestampMonotonic|num);(.InactiveExitTimestampMonotonic|num)),
   execution_us:difference((.ExecMainExitTimestampMonotonic|num);(.ExecMainStartTimestampMonotonic|num))};

def kernel_tags: "psi_task psi_worker psi_iowait_clear_absent psi_group mmfr1_opaque mmfr1_other_field mmfr1_other_value specsei_outside_cluster specsei_cpu3 specsei_cpu4 specsei_cpu5 specsei_cpu6 specsei_cpu7 specsei_only cpu_other_variation touch_rejected touch_eilseq touch_other gesture_failed gesture_eagain gesture_retention_refused color_enodata color_other ep0out_cancel regulatory_country regulatory_invalid wlan_tx_flush its_ids its_pages iommu_fault ufs_warning kernel_fault oom_message gpt_message usb_phy_unconfirmed usb_wake_failed usb_warning rproc_fault dummy_supply regulator_message firmware_message taint_message efi_message";
def service_tags:
  "restart timeout failure oom" as $reason |
  $reason + " " + ([services|split(" ")[] as $u | $reason|split(" ")[] | $u+"_"+.]|join(" "));
def journal($tags):
  {query:(.query|choice("ok failed")), counts:
     (map_by(($tags+" other"); fields("count first_us last_us peak_per_second";num))
      | with_entries(select(.value.count!=null)))} +
  fields("records opaque cap_hit oldest_us newest_us";num) |
  .coverage = (
    if .query!="ok" or .records==null then "unavailable"
    elif .cap_hit!=0 or .opaque!=0 then "partial"
    elif .records==0 then "empty"
    else "retained_records" end);
def logs:
  {kernel: (prefix("kernel.") | journal(kernel_tags) + fields("specsei_unique_cpus";num)),
   desktop: (prefix("desktop.") | journal("unknown_move unknown_end invalid_fb failed_fb pam_binding dock_binding handle_binding libinput_lag graphics_other") +
     fields("fb_coincident_seconds unknown_in_pam_seconds lag_max_ms";num)),
   sleep: (prefix("sleep.") | journal("intent entry returned completed failed inhibitor_message")),
   service: (prefix("service.") | journal(service_tags)),
   crash: (prefix("crash.") | journal("kwin_session kwin_other kwin_keyboard_test kwin_session_sigxfsz kwin_other_sigxfsz kwin_keyboard_test_sigxfsz plasmashell uke"))};
def packages:
  fields("uke-control uke-control-gui-qt uke-plasma-keyboard-rs uke-core-meta uke-recoveryctl upower kwin plasma-workspace powerdevil wireplumber pipewire";
    if .!=null and test("^[0-9]{1,5}([.][0-9]{1,5}){1,5}-[0-9]{1,5}[.]fc[0-9]{1,3}([.]uke[0-9]{1,5})?$")
    then . else null end);
def battery:
  fields("begin_cs end_cs";num) +
  {percent:(.percent|num|check(.==null or .<=100))} +
  {temp_deci_c:(if .temp_deci_c!=null then .temp_deci_c|check(test("^-?[0-9]{1,5}$"))|tonumber else null end)};

parse |
(.clk_tck|num) as $hz |
{schema:(.schema|num), kernel, mode, clk_tck:$hz, page_size:(.page_size|num),
 clock:(.samples|clocks), samples:(.samples|map(observation)),
 battery:(prefix("battery.")|map_by("before after";battery)),
 readings:(.samples|sample_stats($hz)), totals:(.samples[-1]|fields(counters;num)),
 logs:((prefix("log.")|logs) +
       {separate_sleep_phases:(.schema=="2"), strict_timeout_match:(.schema=="2")}),
 units:(prefix("unit.")|map_by((services+" graphical");unit)),
 process_memory:(prefix("memory.")|map_by((processes+" ssc_root ssc_sensors adsp_audio");
   fields("Pss_kib Pss_Anon_kib Pss_Shmem_kib SwapPss_kib same_inode changed_inode no_stored_file unreadable";num))),
 packages:(prefix("rpm.")|packages),
 sleep_mode:(.["suspend.mode"]|choice("s2idle shallow deep")),
 storage:(prefix("storage.")|map_by("sda sdb sdc sdd sde sdf";fields("nr_requests read_ahead_kib";num))),
 zswap:(.["vm.zswap"]|choice("Y N other")),
 firmware:(prefix("firmware.")|fields("adsp cdsp wpss";choice("offline suspended running crashed detached attached other"))),
 query:fields("rpm.query units.query system.query";choice("ok failed partial")),
 device:fields("system.failed_units system.pstore_entries system.taint system.selinux_enforcing thermal.zones thermal.readable thermal.enabled usb.typec_dt usb.ucsi_bound memory.cap_hit iio.ssc iio.readable iio.enabled iio.accel.enabled sound.cards sound.ucm_alias sound.closed sound.open sound.unreadable storage.tee_node storage.hwkm_node vm.swappiness vm.zram_devices";num)
}
