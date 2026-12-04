# Fedora Copr invokes:
# make -f <repository>/.copr/Makefile srpm outdir="<outdir>" spec="<spec_path>"
SHELL := /usr/bin/bash
.SHELLFLAGS := -eu -o pipefail -c

ROOT := $(abspath $(dir $(lastword $(MAKEFILE_LIST)))/..)
outdir ?=
spec ?= $(ROOT)/packaging/frostnova.spec

srpm:
	test -n "$(outdir)"
	test -f "$(spec)"
	dnf -y install rpm-build rpmdevtools
	set -euo pipefail; \
	name=$$(sed -n 's/^Name:[[:space:]]*//p' "$(spec)"); \
	commit=$$(git -C "$(ROOT)" rev-parse --short=12 HEAD); \
	version=$$(git -C "$(ROOT)" describe --exact-match --match 'frostnova-[0-9]*' HEAD 2>/dev/null | sed 's/^frostnova-//' || true); \
	version=$${version:-$$(sed -n 's/^Version:[[:space:]]*//p' "$(spec)")}; \
	version=$${version//-/.}; \
	release=$$(git -C "$(ROOT)" rev-list --count HEAD); \
	date=$$(LC_ALL=C date -u +'%a %b %d %Y'); \
	work=$$(mktemp -d); \
	trap 'rm -rf "$$work"' EXIT; \
	mkdir -p "$(outdir)" "$$work/top/SOURCES"; \
	git -C "$(ROOT)" archive --prefix="$$name-$$version/" -o "$$work/top/SOURCES/$$name-$$version.tar" HEAD; \
	touch -d '@0' "$$work/top/SOURCES/$$name-$$version.tar"; \
	gzip -9n "$$work/top/SOURCES/$$name-$$version.tar"; \
	cp "$(spec)" "$$work/top/frostnova.spec"; \
	sed -i \
		-e "s/^Release:.*/Release:        $$release%{?dist}/" \
		-e "s/^%changelog/%changelog\n* $$date Fedora Copr <build@copr.fedorainfracloud.org> - $$version-$$release\n- Build FrostNova commit $$commit from SCM/" \
		"$$work/top/frostnova.spec"; \
	rpmbuild -bs \
		-D "_topdir $$work/top" \
		-D "_srcrpmdir $(outdir)" \
		-D "dist %{nil}" \
		"$$work/top/frostnova.spec"

.PHONY: srpm
