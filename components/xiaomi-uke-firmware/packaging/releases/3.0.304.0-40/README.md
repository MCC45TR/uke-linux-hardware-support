# Uke firmware 3.0.304.0-40

Run `prepare.sh` with the original release 39 submission and the output directory.
The signed Senemos Dev 7.4.0 revision 81 profile supports idle preparation.
Only Dev 42 and 81 can retry after a failed first boot. The managed service
checks the exact source and local firmware, an offline CDSP, a healthy
detached keyboard and zero module references. It rechecks the unbound
consumer before publication and restores the driver through ExecStopPost.
