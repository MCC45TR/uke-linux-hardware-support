# Pressure-aware background commands

Run `uke-psi-background -- COMMAND [ARGUMENTS...]` as the desktop user to
start a command in its own transient scope in the Uke background slice.
Choose a batch job that can tolerate a short slowdown, such as a local
conversion. The command keeps its ordinary exit status.

Use `uke-psi-background --foreground-pid PID -- COMMAND [ARGUMENTS...]` to
base the slowdown on one foreground application's memory and I/O pressure.
Select a process in its own service or scope under your systemd user manager.
The kernel reports pressure for that whole service or scope, including its
children. The original form observes system-wide pressure. In foreground
mode, monitoring stops and its limit is cleared when the selected process
exits or a move to another cgroup is detected.

Separate kernel PSI watches signal memory and I/O stalls. The scope then
receives up to 20% of one CPU. Six seconds without another event clears the
quota. The command also clears its quota when the supervised process exits.
The user's foreground session and OOM policy continue to use Fedora's
existing configuration.

The watches use two-second windows with 150 ms of memory stalls or 200 ms of
I/O stalls. The tool logs quota changes to standard error. It requires a
systemd user session, cgroup v2 and kernel PSI support.
