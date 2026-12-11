# DAMON advice for a private file mapping

`sudo uke-damon-cold PID ABSOLUTE_FILE` runs a short opt-in profile for a
process belonging to the invoking account. The file must have one private
read-only mapping of three pages to 8 MiB. The application needs to keep the
range and its file offset in place during the observation.

Repeat `--also ABSOLUTE_FILE` to select up to four distinct backing files
in the same process. Each file must meet the same mapping conditions.
The selected mappings share one byte and time budget and cover at most
8 MiB combined. DAMON observes the supplied ranges and leaves gaps out of
the profile. The report adds `mapping_count` for multiple mappings and
reports their combined size in `mapping_bytes`.

```sh
sudo uke-damon-cold PID /path/to/first.dat --also /path/to/second.dat --budget-kib 128
```

The selected virtual range is monitored for inactivity. DAMON applies
`MADV_COLD` to eligible ranges, with a 2 ms and 512 KiB quota per second and
a kernel limit of 16 scheme snapshots. The advice makes eligible pages
reclaimable earlier through the normal kernel policy. The output reports bytes
advised. Memory retained, swap activity and response latency require separate
measurement.

Use `--idle-ms` to require an idle interval of 100 to 10,000 ms in
100 ms steps. The defaults are 600 ms of idle time and a four-second
observation. The observation rounds the idle interval up to a second
and adds two seconds, with a four-second minimum and a 12-second maximum.
`--budget-kib` limits the bytes advised per second to a whole number
of kernel pages, up to 512 KiB. The 2 ms time quota applies throughout.
The output with these options includes the requested age, byte budget
and observation length.

```sh
sudo uke-damon-cold PID ABSOLUTE_FILE --idle-ms 3000 --budget-kib 128
```

Use `--free-watermarks HIGH,MID,LOW` to gate the selected scheme on
the kernel's free-memory rate. Supply descending rates per thousand.
Above high and below low the scheme pauses. Below mid and above low
the scheme resumes. Between mid and high it keeps its previous state.
The idle worker checks once per second. The ordinary observation time
and advice quotas still apply, including when the scheme stays paused.
The output includes configured watermarks and observed advice totals.

```sh
sudo uke-damon-cold PID ABSOLUTE_FILE --free-watermarks 500,400,200
```

The rate uses free pages. Allow for normal kernel cache use when
selecting the thresholds. [Kernel DAMON watermarks](https://docs.kernel.org/admin-guide/mm/damon/usage.html#schemes-n-watermarks)

The command requires a vacant DAMON sysfs configuration and releases its
instance on completion or a handled signal. Use one DAMON administration tool
at a time. The system's MGLRU setting remains in effect.
