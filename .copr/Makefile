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
	$(ROOT)/packaging/build-srpm "$(outdir)" "$(spec)"

.PHONY: srpm
