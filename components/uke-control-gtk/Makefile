SHELL := /bin/bash
.SHELLFLAGS := -Eeuo pipefail -c
.ONESHELL:
.PHONY: all prepare validate check srpm
package := uke-control-gtk
version := $(shell awk '/^Version:/ {print $$2; exit}' $(package).spec)
outdir ?= $(CURDIR)/build/srpm
TARGET_ARCH ?= aarch64
CONTROL_SOURCE ?= $(CURDIR)/../uke-control
SOURCE_DATE_EPOCH ?= 1798329600
source_tar = tar --sort=name --mtime=@$(SOURCE_DATE_EPOCH) --owner=0 --group=0 --numeric-owner --mode='u+rwX,go+rX,go-w'
CARGO_TARGET_DIR ?= $(CURDIR)/build/cargo
export CARGO_TARGET_DIR
all: prepare
	cargo build --manifest-path native/Cargo.toml
	cargo build --manifest-path ui/Cargo.toml
	ln -sfn "$(CARGO_TARGET_DIR)/debug/uke-control-gtk" build/uke-control-gtk
prepare: validate
	mkdir -p build
	bash src/client-source "$(CONTROL_SOURCE)" ui
check: prepare
	cargo test --manifest-path native/Cargo.toml
	cargo test --manifest-path ui/ukectl/Cargo.toml --lib tui::process
	cargo test --manifest-path ui/Cargo.toml
validate:
	test -s LICENSE -a -s ui/src/main.rs -a -s native/src/lib.rs
	test -s data/org.uke.Control.Gtk.desktop -a -s data/org.uke.Control.Gtk.svg
	for file in ui/Cargo.toml native/Cargo.toml; do grep -Fxq 'version = "$(version)"' "$$file"; done
srpm: validate
	umask 022
	export SOURCE_DATE_EPOCH=$(SOURCE_DATE_EPOCH)
	top="$$(realpath -m "$(outdir)/rpmbuild")"
	mkdir -p "$$top"/{BUILD,BUILDROOT,RPMS,SRPMS,SOURCES,SPECS}
	work=$$(mktemp -d)
	trap 'rm -r -- "$$work"' EXIT
	bash src/client-source "$(CONTROL_SOURCE)" "$$work/ui"
	install -m644 "$$work/ui/ukectl/data/action-catalog.json" "$$top/SOURCES/action-catalog.json"
	$(source_tar) -czf "$$top/SOURCES/uke-control-client-source.tar.gz" -C "$$work" ui/ukectl/Cargo.toml ui/ukectl/src
	$(source_tar) -czf "$$top/SOURCES/$(package)-$(version).tar.gz" --transform 's,^,$(package)-$(version)/,' LICENSE README.md Makefile src tests data shared native/Cargo.toml native/src ui/Cargo.toml ui/src $(package).spec
	install -m644 $(package).spec "$$top/SPECS/"
	touch -d "@$$SOURCE_DATE_EPOCH" "$$top/SOURCES/"{action-catalog.json,uke-control-client-source.tar.gz,$(package)-$(version).tar.gz} "$$top/SPECS/$(package).spec"
	(cd "$$top"; rpmbuild -bs --nodeps --target $(TARGET_ARCH) --define '_buildhost uke-builder' --define '_topdir .' \
		--define 'use_source_date_epoch_as_buildtime 1' --define 'source_date_epoch_from_changelog 0' "SPECS/$(package).spec")
	install -m644 "$$top/SRPMS/uke-control-gui-gtk-$(version)-"*.src.rpm "$(outdir)/"
