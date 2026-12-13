SHELL := /bin/bash
.SHELLFLAGS := -Eeuo pipefail -c
.ONESHELL:
outdir ?= $(CURDIR)/build/srpm
.PHONY: srpm
# Source input for independent Rawhide builds and retained stable/test cohorts.
srpm:
	bash packaging/source.sh '$(outdir)'

.PHONY: check-chrome
check-chrome:
	bash -n src/uke-chrome-video
	bash tests/chrome-launcher.sh src/uke-chrome-video
	node --test tests/chrome/*.test.mjs
