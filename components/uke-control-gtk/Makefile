SHELL := /bin/bash
.SHELLFLAGS := -Eeuo pipefail -c
.ONESHELL:
.PHONY: validate srpm
package := uke-control-gtk
version := $(shell awk '/^Version:/ {print $$2; exit}' $(package).spec)
outdir ?= $(CURDIR)/build/srpm
TARGET_ARCH ?= aarch64
CONTROL_SOURCE ?= $(CURDIR)/../uke-control
CONTROL_VERSION ?= $(shell awk -F '"' '/^version = / {print $$2; exit}' '$(CONTROL_SOURCE)/ukectl/Cargo.toml')
SOURCE_DATE_EPOCH ?= 1793577600
validate:
	test -s LICENSE -a -s CMakeLists.txt -a -s src/main.cpp
	test -s data/org.uke.Control.Gtk.desktop -a -s data/org.uke.Control.Gtk.svg
srpm: validate
	top="$$(realpath -m "$(outdir)/rpmbuild")"
	mkdir -p "$$top"/{BUILD,BUILDROOT,RPMS,SRPMS,SOURCES,SPECS}
	bash "$(CONTROL_SOURCE)/packaging/client-source-kit.sh" "$(CONTROL_SOURCE)" \
	  "$$top/SOURCES/uke-control-client-source.tar.gz" "$(SOURCE_DATE_EPOCH)" "$(CONTROL_VERSION)"
	tar --sort=name --mtime=@$(SOURCE_DATE_EPOCH) --owner=0 --group=0 --numeric-owner -czf "$$top/SOURCES/$(package)-$(version).tar.gz" --transform 's,^,$(package)-$(version)/,' LICENSE README.md CMakeLists.txt Makefile src tests data referances native ui/Cargo.toml ui/src $(package).spec
	bash src/catalog-input "$(CONTROL_SOURCE)" > "$$top/SOURCES/action-catalog.json"
	cp $(package).spec "$$top/SPECS/"
	rpmbuild -bs --nodeps --target $(TARGET_ARCH) --define '_buildhost uke-builder' --define "_topdir $$top" "$$top/SPECS/$(package).spec"
	mkdir -p "$(outdir)"
	install -m644 "$$top/SRPMS/"*.src.rpm "$(outdir)/"
