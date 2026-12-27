# Wi-Fi Direct on a shared station

The Dev overlay updates the P2P transmitter and advertised device address
after NetworkManager changes the interface MAC. It only follows the owner of
the shared station. Group addresses, dedicated P2P interfaces and per-network
address policies keep their existing behavior.

Run `bash /path/to/prepare /path/to/signed-fedora.src.rpm 1` from an empty
directory on the development PC. The script verifies Fedora's signatures,
keeps the Fedora epoch and release, appends the Uke revision and excludes
the optional GUI and Python documentation examples. The source RPM includes
the hardware-independent address checks. The binary keeps Fedora's D-Bus
name, configuration and service. No kernel changes are required.

The existing PC Rawhide watcher checks the current source twice daily.
The active lock identifies the last successful Fedora base, Uke revision
and Dev build. A newer signed base must pass the ownership checks and
produce two identical source packages. The watcher archives the upload in
the configured SRPM directory and submits only to Dev for Rawhide AArch64.
A failed job leaves the prior lock in place and writes a notice and a
user-service journal entry. Device installation remains separate.

## Return to Fedora

Review any Fedora change that refreshes P2P on external MAC events. Confirm
an ordinary signed Fedora update passes shared and dedicated address tests,
discovery, negotiation and reconnection. A higher Fedora version or release
takes priority. Once verified, write the accepted version to the nonempty
`wpa_supplicant.stock` marker in the watcher's state directory. For early
rollback, preview a DNF downgrade to the saved signed Fedora AArch64 RPM.
Check that only wpa_supplicant changes. Restore the service during a planned
Wi-Fi reconnect window and verify the original network and MAC policies.
