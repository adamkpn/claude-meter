# claude-meter — single entrypoint for build, test, install, release and security.
# Targets wrap the commands in Cargo.toml / scripts/ / README.md; run `make` for the list.

.DEFAULT_GOAL := help
SHELL := /bin/sh

APP         := claude-meter
VERSION     := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
BUNDLE      := target/$(APP).app
INSTALL_DIR ?= /Applications
CONFIG_DIR  := $(HOME)/Library/Application Support/$(APP)
BUMP        ?= patch
SEVERITY    ?= HIGH,CRITICAL
SEC_OUT     := target/security

# Scanners run as throwaway containers with pinned versions — nothing to install.
# The named volume caches Trivy's vulnerability DB between runs.
TRIVY_IMAGE    ?= aquasec/trivy:0.77.0
GITLEAKS_IMAGE ?= zricethezav/gitleaks:v8.30.1
TRIVY := docker run --rm -v $(APP)-trivy-cache:/root/.cache/trivy -v "$(CURDIR)":/src -w /src $(TRIVY_IMAGE) --quiet
# Point Trivy at the repo allowlist explicitly, only when one exists.
TRIVY_IGNORE := $(if $(wildcard .trivyignore),--ignorefile /src/.trivyignore,)
# gitleaks runs as root over a bind mount owned by another uid; without this
# git aborts with "detected dubious ownership in repository".
GITLEAKS_GIT := -e GIT_CONFIG_COUNT=1 -e GIT_CONFIG_KEY_0=safe.directory -e GIT_CONFIG_VALUE_0=/repo

##@ 📖 Help

help: ## Show this help
	@awk 'BEGIN {FS = ":.*##"} \
		/^##@/ { printf "\n\033[1m%s\033[0m\n", substr($$0, 5); next } \
		/^[a-zA-Z_0-9-]+:.*?##/ { printf "  \033[36m%-14s\033[0m %s\n", $$1, $$2 }' \
		$(MAKEFILE_LIST)
	@printf "\n\033[2mVars: BUMP INSTALL_DIR SEVERITY TRIVY_IMAGE GITLEAKS_IMAGE   (version $(VERSION))\033[0m\n\n"

##@ 🏗️ Build

build: ## Build the optimized binary (target/release/claude-meter)
	cargo build --release

bundle: ## Build target/claude-meter.app (menu-bar only, ad-hoc signed)
	./scripts/bundle.sh

##@ 🧪 Test

test: ## Run all unit tests
	cargo test

verify: fmt-check lint test build ## Format, lint, test and build — the full pre-merge gate
	@echo "✅ verify passed"

##@ 🎨 Lint & format

lint: ## Clippy on all targets, warnings are errors
	cargo clippy --all-targets -- -D warnings

fmt: ## Format the code in place
	cargo fmt

fmt-check: ## Check formatting without writing
	cargo fmt --check

##@ 🚀 Run

run: ## Run from source with fetch logging on stderr
	cargo run --release

##@ 📲 Install

install: bundle ## Install the .app to /Applications and launch it (quits a running copy first)
	@pkill -x $(APP) 2>/dev/null && sleep 1 || true
	rm -rf "$(INSTALL_DIR)/$(APP).app"
	ditto $(BUNDLE) "$(INSTALL_DIR)/$(APP).app"
	open "$(INSTALL_DIR)/$(APP).app"
	@echo "✅ installed $(INSTALL_DIR)/$(APP).app — add it in System Settings → Login Items to start at login"

uninstall: ## Quit and remove the .app from /Applications (keeps your config)
	@pkill -x $(APP) 2>/dev/null || true
	rm -rf "$(INSTALL_DIR)/$(APP).app"

purge: uninstall ## Uninstall and delete the config too (asks for confirmation first)
	@echo "About to delete: $(CONFIG_DIR)/"
	@printf "Proceed? [y/N] "; read ans; [ "$$ans" = "y" ] || { echo "aborted"; exit 1; }
	rm -rf "$(CONFIG_DIR)"

##@ 🏷️ Release

version: ## Print the version in Cargo.toml
	@echo $(VERSION)

release-pr: ## Bump the version on release/vX.Y.Z off origin/main, verify, push and open a PR (BUMP=patch|minor|major|X.Y.Z)
	./scripts/release.sh pr $(BUMP)

tag: ## After the release PR merges: tag main as vX.Y.Z and push the tag
	./scripts/release.sh tag

##@ 🔒 Security

audit: ## Dependency CVEs in Cargo.lock (RustSec, via cargo audit)
	@command -v cargo-audit >/dev/null || { echo "❌ cargo-audit missing: cargo install cargo-audit --locked"; exit 1; }
	cargo audit

scan-fs: require-docker ## Trivy: dependency CVEs + hardcoded secrets + misconfig
	$(TRIVY) fs --scanners vuln,secret,misconfig \
		--severity $(SEVERITY) --exit-code 1 \
		--skip-dirs target $(TRIVY_IGNORE) .

scan-secrets: require-docker ## Gitleaks: leaked credentials across full git history
	docker run --rm -v "$(CURDIR)":/repo $(GITLEAKS_GIT) $(GITLEAKS_IMAGE) \
		git /repo --redact --verbose

sbom: require-docker ## Write a CycloneDX SBOM of the dependencies to target/security/
	@mkdir -p $(SEC_OUT)
	$(TRIVY) fs --format cyclonedx --skip-dirs target \
		--output /src/$(SEC_OUT)/sbom.cdx.json .
	@echo "wrote $(SEC_OUT)/sbom.cdx.json"

security: audit scan-fs scan-secrets ## Fast gate: dependency CVEs, secrets, misconfig
	@echo "✅ security passed"

security-full: security sbom ## Pre-release gate: security + SBOM
	@echo "✅ security-full passed"

##@ 🧹 Clean

clean: ## Remove target/ (build output, .app, security artifacts; asks first)
	@echo "About to delete: target/"
	@printf "Proceed? [y/N] "; read ans; [ "$$ans" = "y" ] || { echo "aborted"; exit 1; }
	cargo clean

require-docker:
	@docker info >/dev/null 2>&1 || { \
		echo "❌ Docker is not running — start Docker Desktop."; \
		echo "   Needed for: scan-fs, scan-secrets, sbom"; \
		exit 1; }

# Every target, no exceptions — a directory sharing a target name would make
# make treat that target as already up to date.
.PHONY: help build bundle test verify lint fmt fmt-check run install uninstall purge \
	version release-pr tag audit scan-fs scan-secrets sbom security security-full \
	clean require-docker
