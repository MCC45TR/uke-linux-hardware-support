SHELL := /bin/bash
.SHELLFLAGS := -Eeuo pipefail -c
.ONESHELL:
.DEFAULT_GOAL := validate
.PHONY: validate srpm qt-bindings
package := uke-control-qt
version := $(shell awk '/^Version:/ {print $$2; exit}' packaging/$(package).spec)
outdir ?= $(CURDIR)/build/srpm
TARGET_ARCH ?= aarch64
control_source_override := $(filter-out undefined,$(origin CONTROL_SOURCE) $(origin CONTROL_VERSION))
# The client SDK and white-balance archives are pinned independently of the UI.
signed_sources := $(CURDIR)/references/1.50.0
CONTROL_SOURCE ?= $(CURDIR)/../uke-control
CONTROL_VERSION ?= $(shell awk -F '"' '/^version = / {print $$2; exit}' '$(CONTROL_SOURCE)/ukectl/Cargo.toml')
SOURCE_DATE_EPOCH ?= 1798392180
CXX_QT_SOURCE ?= $(outdir)/qt-binding-sources/cxx-qt-0.10.0.tar.gz
CLANG_FORMAT_SOURCE ?= $(outdir)/qt-binding-sources/clang-format-0.3.0.crate
$(CXX_QT_SOURCE):
	mkdir -p "$(@D)"
	curl -qfL --retry 3 --output "$@.tmp" https://codeload.github.com/KDAB/cxx-qt/tar.gz/refs/tags/v0.10.0
	printf '%s  %s\n' 234d79c8cb8c6ace4e5c83babdfabc916551f1260942c2328c43fb9c5de7bdc7 "$@.tmp" | sha256sum --check --strict
	mv "$@.tmp" "$@"
$(CLANG_FORMAT_SOURCE):
	mkdir -p "$(@D)"
	curl -qfL --retry 3 --output "$@.tmp" https://static.crates.io/crates/clang-format/clang-format-0.3.0.crate
	printf '%s  %s\n' 696283b40e1a39d208ee614b92e5f6521d16962edeb47c48372585ec92419943 "$@.tmp" | sha256sum --check --strict
	mv "$@.tmp" "$@"
qt-bindings: $(CXX_QT_SOURCE) $(CLANG_FORMAT_SOURCE)
	printf '%s  %s\n' 234d79c8cb8c6ace4e5c83babdfabc916551f1260942c2328c43fb9c5de7bdc7 "$(CXX_QT_SOURCE)" \
	  696283b40e1a39d208ee614b92e5f6521d16962edeb47c48372585ec92419943 "$(CLANG_FORMAT_SOURCE)" | sha256sum --check --strict
validate:
	test -s LICENSE -a -s CMakeLists.txt -a -s src/bridge.cpp
	test "$(version)" = "$$(awk -F '"' '/^version = / {print $$2; exit}' native/Cargo.toml)"
	test "$(version)" = "$$(awk -F '"' '/^version = / {print $$2; exit}' qt-model/Cargo.toml)"
	test -s data/org.uke.ControlQt.desktop -a -s data/org.uke.ControlQt.svg
	(cd "$(signed_sources)" && sha256sum --check --strict SHA256SUMS)
	if test -f ../uke-control/tests/fixtures/tui.json; then cmp tests/fixtures/tui.json ../uke-control/tests/fixtures/tui.json; fi
srpm: validate qt-bindings
	umask 022
	export SOURCE_DATE_EPOCH=$(SOURCE_DATE_EPOCH)
	top="$$(realpath -m "$(outdir)/rpmbuild")"
	mkdir -p "$$top"/{BUILD,BUILDROOT,RPMS,SRPMS,SOURCES,SPECS}
	tar --sort=name --mtime=@$(SOURCE_DATE_EPOCH) --owner=0 --group=0 --numeric-owner --mode='u+rwX,go+rX,go-w' --exclude=native/target --exclude=native/.cargo --exclude=native/Cargo.lock -czf "$$top/SOURCES/$(package)-$(version).tar.gz" --transform 's,^,$(package)-$(version)/,' LICENSE README.md CMakeLists.txt Makefile src native tests data packaging po changelog qt-model/Cargo.toml qt-model/build.rs qt-model/src qt-model/include
	if [[ -n "$(control_source_override)" ]]; then
		bash "$(CONTROL_SOURCE)/packaging/client-source-kit.sh" "$(CONTROL_SOURCE)" \
		  "$$top/SOURCES/uke-control-client-source.tar.gz" "$(SOURCE_DATE_EPOCH)" "$(CONTROL_VERSION)"
		tar -C "$(CONTROL_SOURCE)" --sort=name --mtime=@$(SOURCE_DATE_EPOCH) --owner=0 --group=0 --numeric-owner \
		  --transform 's,^,uke-control/,' -czf "$$top/SOURCES/uke-control-rust-client.tar.gz" ukectl/Cargo.toml ukectl/src ukectl/data
	else
	  install -m644 "$(signed_sources)"/uke-control-{client-source,rust-client}.tar.gz "$$top/SOURCES/"
	fi
	install -m644 "$(signed_sources)/uke-o82-white-balance-0.3.0.tar.xz" "$$top/SOURCES/"
	install -m644 "$(CXX_QT_SOURCE)" "$$top/SOURCES/cxx-qt-0.10.0.tar.gz"
	install -m644 "$(CLANG_FORMAT_SOURCE)" "$$top/SOURCES/clang-format-0.3.0.crate"
	install -m644 packaging/$(package).spec "$$top/SPECS/"
	touch -d "@$$SOURCE_DATE_EPOCH" "$$top/SOURCES/"{$(package)-$(version).tar.gz,uke-control-{client-source,rust-client}.tar.gz,uke-o82-white-balance-0.3.0.tar.xz,cxx-qt-0.10.0.tar.gz,clang-format-0.3.0.crate} "$$top/SPECS/$(package).spec"
	(cd "$$top"; rpmbuild -bs --nodeps --target $(TARGET_ARCH) --define '_buildhost uke-builder' --define '_topdir .' \
		--define 'use_source_date_epoch_as_buildtime 1' --define 'source_date_epoch_from_changelog 0' "SPECS/$(package).spec")
	mkdir -p "$(outdir)"
	install -m644 "$$top/SRPMS/uke-control-gui-qt-$(version)-"*.src.rpm "$(outdir)/"
.PHONY: test-applet-load
test-applet-load:
	mkdir -p build
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -std=c++20 -Wall -Wextra -Werror $(LDFLAGS) tests/applet-load.cpp $$(pkg-config --cflags --libs Qt6Gui Qt6Qml) -o build/applet-load
	runtime=$$(mktemp -d)
	trap 'rm -rf -- "$$runtime"' EXIT
	XDG_RUNTIME_DIR="$$runtime" QT_QPA_PLATFORM=offscreen QT_QPA_PLATFORMTHEME=generic QT_QUICK_BACKEND=software build/applet-load "$(CURDIR)/src/plasma-applet/contents/ui/main.qml"
	bash tests/applet-cache.sh
