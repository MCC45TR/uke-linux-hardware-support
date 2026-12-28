# SPDX-License-Identifier: MIT
# Compare observed rates. This does not establish functional acceptance,
# energy savings or a cause for the change. Keep all trials including outliers.
def require(test; reason): if test then . else error(reason) end;
def uniform: length>0 and (unique|length)==1;
def disjoint:
  sort_by(.clock.begin_cs) as $s |
  all(range(1;length); . as $i | $s[$i].clock.begin_cs > $s[$i-1].clock.end_cs);
def build: {kernel, packages};
def context: .samples[0].conditions + {clk_tck,page_size,sleep_mode};
def bracketed:
  .battery.before.begin_cs != null and
  .battery.before.begin_cs <= .battery.before.end_cs and
  .battery.before.end_cs <= .clock.begin_cs and
  .clock.end_cs <= .battery.after.begin_cs and
  .battery.after.begin_cs <= .battery.after.end_cs;
def pm_covered:
  # active and suspended are each independently truncated to ms.
  (.readings.pm.usb.active_ms + .readings.pm.usb.suspended_ms) as $ms |
  (.clock.elapsed.min_s * 1000 - 2 <= $ms and $ms <= .clock.elapsed.max_s * 1000 + 2);
def complete:
  .schema == 2 and .mode=="meter" and
  all(.query[]; .=="ok") and all(.packages[]; .!=null) and
  all(context[]; .!=null and .!="other") and
  all(.samples[]; .["resources.unreadable"]==0 and .["proc.unreadable"]==0) and
  all(.battery[]; .temp_deci_c!=null and .percent!=null) and bracketed and
  .readings.delta["suspend.success"]==0 and .readings.delta["suspend.fail"]==0 and
  .readings.cpu_busy_pct!=null and .readings.pm.usb.suspended_fraction!=null and pm_covered and
  .device["system.failed_units"]==0 and .device["system.pstore_entries"]==0 and
  .device["system.selinux_enforcing"]==1 and .device["thermal.zones"]>0 and
  .device["thermal.zones"]==.device["thermal.enabled"];
def rates:
  .clock.elapsed.midpoint_s as $t |
  def per_s: if .!=null then ./$t else null end;
  {elapsed_s:$t, before_deci_c:.battery.before.temp_deci_c, after_deci_c:.battery.after.temp_deci_c,
   before_percent:.battery.before.percent, after_percent:.battery.after.percent,
   cpu_busy_pct:.readings.cpu_busy_pct,
   timer_irq_per_s:(.readings.delta["irq.timer"]|per_s),
   ufs_irq_per_s:(.readings.delta["irq.ufs"]|per_s),
   wlan_candidate_irq_per_s:(.readings.delta["irq.wlan_candidate"]|per_s),
   cpu_some_us_per_s:(.readings.delta["pressure.cpu.some_us"]|per_s),
   io_some_us_per_s:(.readings.delta["pressure.io.some_us"]|per_s),
   major_faults_per_s:(.readings.delta["vm.pgmajfault"]|per_s),
   sda_written_bytes_per_s:(.readings.disk.sda.written_bytes|per_s),
   usb_suspended_fraction:.readings.pm.usb.suspended_fraction,
   ufs_suspended_fraction:.readings.pm.ufs.suspended_fraction,
   display_suspended_fraction:.readings.pm.display.suspended_fraction,
   gpu_suspended_fraction:.readings.pm.gpu.suspended_fraction,
   moisture_cpu_us_per_s:(.readings.cgroup["uke-control-moisture-notify"].cpu_us|per_s),
   moisture_child_s_per_s:(.readings.process.moisture.waited_s|per_s),
   protection_cpu_us_per_s:(.readings.cgroup["uke-charge-protection"].cpu_us|per_s),
   upower_cpu_us_per_s:(.readings.cgroup.upower.cpu_us|per_s),
   kwin_cpu_us_per_s:(.readings.cgroup["plasma-kwin_wayland"].cpu_us|per_s),
   keyboard_cpu_s_per_s:(.readings.process.keyboard.own_s|per_s),
   locker_cpu_s_per_s:(.readings.process.locker.own_s|per_s)};
def spread:
  sort as $s | (length/2|floor) as $m |
  {trials:., min:$s[0], max:$s[-1],
   median:(if length%2==1 then $s[$m] else ($s[$m-1]+$s[$m])/2 end)};
def summary:
  if any(.[]; .==null) then null
  else .[:$n] as $a | .[$n:] as $b |
    {before:($a|spread), after:($b|spread),
     paired_change:([range($n) as $i | $b[$i]-$a[$i]]|spread)}
  end;
def changes($a;$b):
  [($a|keys[]) as $k | select($a[$k]!=$b[$k]) | $k];

require(length==2*$n and $n>=3; "Need at least three complete pairs") |
require(all(.[]; complete); "Missing observations, system sleep, or a failed prerequisite") |
require(([.[].samples[].conditions]|uniform) and (map(context)|uniform); "Different measured conditions") |
.[:$n] as $a | .[$n:] as $b |
require(($a|disjoint) and ($b|disjoint); "Overlapping or repeated measurements") |
require(($a|map(build)|uniform) and ($b|map(build)|uniform); "Software changed within a group") |
changes($a[0].packages + {kernel:$a[0].kernel};$b[0].packages + {kernel:$b[0].kernel}) as $changed |
require(($changed|length)==1; "Need exactly one changed kernel or package in the selected inventory") |
map(rates) as $r |
{pairs:$n, context:(.[0]|context), before:($a[0]|build), after:($b[0]|build),
 changed:$changed[0], metrics:(reduce ($r[0]|keys[]) as $k ({}; .[$k]=($r|map(.[$k])|summary)))}
