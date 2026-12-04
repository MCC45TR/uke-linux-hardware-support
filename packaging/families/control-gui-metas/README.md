# Uke desktop selections

The Plasma selection recommends Fedora's original KRDP package. Open **Remote
Desktop** in KDE System Settings from a running Plasma Wayland session to
configure access. The package leaves service activation and credentials to
the user. Existing firewall rules apply.

The source recipe uses signed desktop metas 1.0.1 from main COPR build 11405264.
It keeps the five package names and changes the Plasma recommendation and its
installed application manifest. Run `make srpm` on the source worker. An
existing copy of the signed parent can be provided with
`UKE_DESKTOP_META_PARENT`.
