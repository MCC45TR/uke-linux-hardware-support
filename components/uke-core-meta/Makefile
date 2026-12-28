SHELL := /bin/bash
.SHELLFLAGS := -Eeuo pipefail -c
.ONESHELL:
.PHONY: validate srpm
version := 1.0.7
package := $(notdir $(CURDIR))
outdir ?= $(CURDIR)/build/srpm
validate:
	bash -n packaging/prepare-uhd-p010.sh
	bash -n packaging/prepare-splash.sh
	bash -n packaging/prepare-chrome-cast.sh
	bash -n packaging/prepare-iris-capture.sh
	bash -n packaging/prepare-iris-packets.sh
	bash -n packaging/prepare-retention.sh
	bash -n packaging/prepare-journal.sh
	bash -n packaging/prepare-video-activity.sh
	printf '[Journal]\nSystemMaxFileSize=1536K\n' | cmp - src/60-uke-journal.conf
	bash tests/kernel-retention.sh src/uke-kernel-retention
	jq -e '.schema_version == 1 and .device == "uke" and .soc == "SM7675" and .hardware_tested == false and .python_target_payload == false' manifests/component.json >/dev/null
	jq -e '.device == "uke" and .hardware_tested == false and .boot_tested == false' src/profile.json >/dev/null
	! grep -Eq '^(Requires|Recommends):.*(python|pypy|libpython|nabu)' packaging/*.spec
srpm: validate
	top="$$(realpath -m "$(outdir)/rpmbuild")"
	mkdir -p "$$top"/{BUILD,BUILDROOT,RPMS,SRPMS,SOURCES,SPECS}
	tar --sort=name --mtime=@1791158400 --owner=0 --group=0 --numeric-owner -cJf "$$top/SOURCES/$(package)-$(version).tar.xz" --transform 's,^,$(package)-$(version)/,' LICENSE README.md src/profile.json
	cp packaging/$(package).spec "$$top/SPECS/"
	rpmbuild -bs --nodeps --target aarch64 --define "_topdir $$top" "$$top/SPECS/$(package).spec"
	mkdir -p "$(outdir)"
	install -m644 "$$top/SRPMS/"*.src.rpm "$(outdir)/"

# Rebuild the cumulative Fedora video package from a verified source RPM.
# The historical console target above remains available for source replay.
.PHONY: uhd-srpm
uhd-srpm: validate
	@test -n "$(BASE_SRPM)" || { echo 'Set BASE_SRPM to the signed Core Meta 1.3.1 source RPM.' >&2; exit 2; }
	mkdir -p -- "$(outdir)"
	bash packaging/prepare-uhd-p010.sh "$(BASE_SRPM)" "$(outdir)/uhd"

.PHONY: iris-srpm
iris-srpm: validate
	bash packaging/prepare-iris.sh "$(BASE_SRPM)" "$(outdir)" "$(RPM_KEYDB)"

.PHONY: chrome-cast-srpm
chrome-cast-srpm: validate
	bash packaging/prepare-chrome-cast.sh "$(BASE_SRPM)" "$(outdir)" "$(RPM_KEYDB)"

.PHONY: iris-capture-srpm
iris-capture-srpm: validate
	bash packaging/prepare-iris-capture.sh "$(BASE_SRPM)" "$(outdir)" "$(RPM_KEYDB)"

.PHONY: iris-packets-srpm
iris-packets-srpm: validate
	bash packaging/prepare-iris-packets.sh "$(BASE_SRPM)" "$(outdir)" "$(RPM_KEYDB)"

.PHONY: retention-srpm
retention-srpm: validate
	bash packaging/prepare-retention.sh "$(BASE_SRPM)" "$(outdir)" "$(RPM_KEYDB)"

.PHONY: journal-srpm
journal-srpm: validate
	bash packaging/prepare-journal.sh "$(BASE_SRPM)" "$(outdir)" "$(RPM_KEYDB)"

.PHONY: video-activity-srpm
video-activity-srpm: validate
	bash packaging/prepare-video-activity.sh "$(BASE_SRPM)" "$(outdir)" "$(RPM_KEYDB)"

# Integrated Plymouth source update. The parent carries the remaining providers.
.PHONY: splash-srpm
splash-srpm: validate
	bash packaging/prepare-splash.sh "$(BASE_SRPM)" "$(outdir)" "$(RPM_KEYDB)"
