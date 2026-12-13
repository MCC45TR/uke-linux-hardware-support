SHELL := /usr/bin/bash
package_dir := $(abspath $(dir $(lastword $(MAKEFILE_LIST)))/..)
spec_file := $(package_dir)/uke-plasma-camera.spec

.PHONY: srpm
srpm:
	@set -euo pipefail; \
	stage=$$(mktemp -d); \
	trap 'rm -rf -- "$$stage"' EXIT; \
	url=$$(rpmspec -P "$(spec_file)" | sed -n 's/^Source0:[[:blank:]]*//p'); \
	[[ "$$url" == https://src.fedoraproject.org/repo/pkgs/plasma-camera/* ]]; \
	archive=$$(basename "$$url"); \
	checksum=$$(basename "$$(dirname "$$url")"); \
	curl --fail --silent --show-error --location --retry 3 --max-time 120 \
		--proto '=https' --proto-redir '=https' --output "$$stage/$$archive" "$$url"; \
	printf '%s  %s\n' "$$checksum" "$$stage/$$archive" | sha512sum --check --strict; \
	cp -- "$(package_dir)"/0*.patch "$$stage/"; \
	mkdir -p -- "$(outdir)"; \
	rpmbuild -bs --define "_sourcedir $$stage" --define "_srcrpmdir $(abspath $(outdir))" "$(spec_file)"
