# SPDX-License-Identifier: MIT

localedir ?= /usr/share/locale
MSGFMT ?= msgfmt
DOMAIN = uke-offline-charge
catalogs = $(wildcard *.po)

.PHONY: install check
install:
	@set -eu; for catalog in $(catalogs); do \
		locale=$${catalog%.po}; \
		destination="$(DESTDIR)$(localedir)/$$locale/LC_MESSAGES"; \
		install -d "$$destination"; \
		$(MSGFMT) --check-format -o "$$destination/$(DOMAIN).mo" "$$catalog"; \
	done

check:
	@set -eu; for catalog in $(catalogs); do \
		$(MSGFMT) --check-format -o /dev/null "$$catalog"; \
	done
