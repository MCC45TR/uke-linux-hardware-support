# DAMON advice for a private file mapping

`sudo uke-damon-cold PID ABSOLUTE_FILE` runs a short opt-in profile for a
process belonging to the invoking account. The file must have one private
read-only mapping of three pages to 8 MiB. Use a mapping that the application
will keep in place during the four-second observation.

The selected virtual range is monitored for inactivity. DAMON applies
`MADV_COLD` to eligible ranges, with a 2 ms and 512 KiB quota per second and
a kernel limit of 16 scheme snapshots. The advice makes eligible pages
reclaimable earlier through the normal kernel policy. The output reports bytes
advised. Memory retained, swap activity and response latency require separate
measurement.

The command requires a vacant DAMON sysfs configuration and releases its
instance on completion or a handled signal. Use one DAMON administration tool
at a time. The system's MGLRU setting remains in effect.
