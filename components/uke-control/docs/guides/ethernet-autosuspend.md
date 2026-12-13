# Temporary RTL8153 autosuspend

`sudo uke-control ethernet autosuspend IFACE SECONDS` allows the kernel to
autosuspend a compatible idle RTL8153 for 1–60 seconds. The interface must be
administratively down. The command admits USB ID `0bda:8153`, revision `31fd`,
with one authorized interface bound to `r8152` under the Uke USB controller.

The lease uses the driver's existing autosuspend delay and reports runtime
status, active time and suspended time. The clock, regulator, USB link and
wakeup policies stay with their current providers.

At the deadline, a link change or a handled interruption, the command restores
the original policy on the same device attachment. A device reconnected on
the same port starts with its own default policy. Use one runtime power policy
tool at a time during a lease. Abrupt termination prevents immediate rollback.
