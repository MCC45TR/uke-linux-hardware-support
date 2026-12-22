SHELL := /bin/bash
.SHELLFLAGS := -Eeuo pipefail -c
.ONESHELL:
.PHONY: srpm
# COPR reads this root rule, with cwd set to the configured source subdirectory.
srpm:
	# Git is absent from COPR's initial source chroot. This rule's location is
	# already supplied by COPR, so root discovery needs no additional tool.
	root="$(abspath $(dir $(lastword $(MAKEFILE_LIST)))/..)"
	subdir="$$(realpath --relative-to="$$root" .)"
	if [[ "$$subdir" == packaging/families/control-gui || "$$subdir" == packaging/families/control-gui-metas ]]; then
		dnf -y --setopt=install_weak_deps=False install make curl jq tar xz gzip rpm-build rpm-sign gnupg2 coreutils bash redhat-rpm-config
		stage="$$root/$$subdir/build/copr-source"
		$(MAKE) -C "$$root/$$subdir" srpm outdir="$$stage"
		mkdir -p "$(outdir)"
		package=uke-control; field=output_evr
		if [[ "$$subdir" == packaging/families/control-gui-metas ]]; then package=uke-desktop-metas; field=desktop_meta_evr; fi
		evr=$$(jq -er ".$$field" "$$root/packaging/families/control-gui/input.json")
		install -m644 "$$stage/$$package-$$evr.src.rpm" "$(outdir)/"
		exit 0
	fi
	if [[ "$$subdir" == packaging/families/control-gui-check || "$$subdir" == components/uke-nfc-ir ]]; then
		dnf -y --setopt=install_weak_deps=False install make tar gzip rpm-build coreutils bash systemd-rpm-macros
		stage="$$root/$$subdir/build/copr-source"
		$(MAKE) -C "$$root/$$subdir" srpm outdir="$$stage"
		mkdir -p "$(outdir)"
		install -m644 "$$stage/"*.src.rpm "$(outdir)/"
		exit 0
	fi
	if [[ "$$subdir" == components/uke-control-qt || "$$subdir" == components/uke-control-gtk ]]; then
		extra=(cmake-rpm-macros)
		if [[ "$$subdir" == components/uke-control-gtk ]]; then extra=(patch cargo-rpm-macros systemd-rpm-macros); fi
		dnf -y --setopt=install_weak_deps=False install make tar gzip rpm-build coreutils bash "$${extra[@]}"
		stage="$$root/$$subdir/build/copr-source"
		$(MAKE) -C "$$root/$$subdir" srpm outdir="$$stage"
		mkdir -p "$(outdir)"
		install -m644 "$$stage/"*.src.rpm "$(outdir)/"
		exit 0
	fi
	if [[ "$$subdir" == components/uke-desktop-integration/packaging/shader-cache ]]; then
		dnf -y --setopt=install_weak_deps=False install make tar gzip rpm-build coreutils bash redhat-rpm-config
		stage="$$root/components/uke-desktop-integration/build/copr-shader-cache"
		$(MAKE) -C "$$root/components/uke-desktop-integration" shader-cache-srpm outdir="$$stage"
		mkdir -p "$(outdir)"
		install -m644 "$$stage/"uke-shader-cache-*.src.rpm "$(outdir)/"
		exit 0
	fi
	if [[ "$$subdir" == packaging/families/freecad ]]; then
		dnf -y --setopt=install_weak_deps=False install make curl jq tar gzip rpm-build coreutils bash cmake-rpm-macros python3-rpm-macros
		stage="$$root/packaging/families/freecad/build/copr-source"
		$(MAKE) -C "$$root/packaging/families/freecad" srpm outdir="$$stage"
		mkdir -p "$(outdir)"
		install -m644 "$$stage/"*.src.rpm "$(outdir)/"
		exit 0
	fi
	if [[ "$$subdir" == packaging/families/uke-* ]]; then
		family="$${subdir##*/}"
		case "$$family" in uke-core|uke-hw|uke-power|uke-sensors|uke-extras|uke-additional|uke-metas|uke-camera|uke-sound) ;; *) exit 1;; esac
		dnf -y --setopt=install_weak_deps=False install git make curl jq xz tar gzip rpm-build coreutils cpio gawk bash kf6-rpm-macros systemd-rpm-macros firewalld-filesystem libxml2 cmake-rpm-macros meson gettext python3-rpm-macros cargo-rpm-macros
		stage="$$root/packaging/families/build/$$family"
		if [[ $$family == uke-sound ]]; then
			dnf -y --setopt=install_weak_deps=False install gcc-c++ alsa-lib-devel alsa-utils pkgconf-pkg-config
		fi
		$(MAKE) -C "$$root/packaging/families" srpm FAMILY="$$family" outdir="$$stage"
		mkdir -p "$(outdir)"
		install -m644 "$$stage/SRPMS/"*.src.rpm "$(outdir)/"
		exit 0
	fi
	case "$$subdir" in
		components/uke-core-meta|components/uke-desktop-metas|components/uke-orangefox-packaging|components/uke-boot|components/uke-desktop-integration|components/uke-control) component="$$subdir"; package=;;
		components/uke-sensors/packaging/libssc|components/uke-sensors/packaging/iio-sensor-proxy|components/uke-sensors/packaging/uke-ssc-fileservice)
			component=components/uke-sensors; package="$${subdir##*/}";;
		components/uke-desktop-packaging/packaging/*)
			component=components/uke-desktop-packaging; package="$${subdir##*/}"
			case "$$package" in material-decoration|plymouth-uke|at-spi2-core|gstreamer1|libaccounts-glib|libwacom|libstdcxx-uke-runtime|mesa) ;; *) echo 'Unreviewed or withdrawn source package' >&2; exit 1;; esac;;
		*) echo 'Unreviewed component or source directory' >&2; exit 1;;
	esac
	dnf -y --setopt=install_weak_deps=False install make curl jq xz tar gzip rpm-build coreutils cpio gawk bash kf6-rpm-macros systemd-rpm-macros firewalld-filesystem libxml2
	stage="$$root/$$component/build/copr-source"
	if test -n "$$package"; then
		$(MAKE) -C "$$root/$$component" srpm PACKAGE="$$package" outdir="$$stage/$$package"
		stage="$$stage/$$package"
	else
		$(MAKE) -C "$$root/$$component" srpm outdir="$$stage"
	fi
	mkdir -p "$(outdir)"
	install -m644 "$$stage/"*.src.rpm "$(outdir)/"
