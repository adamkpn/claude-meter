# claude-meter — single entrypoint for build, test, install, release and security.
# Targets wrap the commands in Cargo.toml / scripts/ / README.md; run `make` for the list.

.DEFAULT_GOAL := help
SHELL := /bin/sh

APP         := claude-meter
# The .app's name is what Finder, Spotlight and /Applications show; the binary stays $(APP).
APP_NAME    := Claude Meter
VERSION     := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
BUNDLE      := target/$(APP_NAME).app
INSTALL_DIR ?= /Applications
CONFIG_DIR  := $(HOME)/Library/Application Support/$(APP)
LOGIN_AGENT := $(HOME)/Library/LaunchAgents/io.github.adamkpn.$(APP).plist
BUMP        ?= patch
SEVERITY    ?= HIGH,CRITICAL
SEC_OUT     := target/security
DIST        := target/dist
PKG         := $(APP)-$(VERSION)
ICONSET     := target/icon/AppIcon.iconset
TARGETS     := aarch64-apple-darwin x86_64-apple-darwin
TARGET_LIST := aarch64-apple-darwin,x86_64-apple-darwin
REPO_URL    := https://github.com/adamkpn/$(APP)

# Desktop widget (widget/): a local-only Xcode build, signed with your own Apple
# Development certificate. Needs full Xcode (not just the Command Line Tools) and xcodegen.
WIDGET_DIR   := widget
WIDGET_BUILD := target/widget
WIDGET_APP   := $(WIDGET_BUILD)/Build/Products/Release/Claude Meter Widget.app
WIDGET_DEST  ?= $(HOME)/Applications
XCODE_DEV    ?= $(firstword $(wildcard /Applications/Xcode*.app/Contents/Developer))
# The team ID is read from the certificate in your keychain, so it isn't committed.
WIDGET_TEAM  ?= $(shell security find-certificate -c "Apple Development" -p 2>/dev/null | openssl x509 -noout -subject 2>/dev/null | sed -n 's/.*OU=\([A-Z0-9]*\).*/\1/p' | head -1)

# dist builds with this pinned rustup toolchain (CI uses the same), so a release
# doesn't depend on whichever rustc is first in PATH. A Homebrew cargo ignores
# rustup targets, so dist puts the toolchain's own bin directory first.
RUST_TOOLCHAIN ?= 1.100.1
# Lazy (=) so only dist looks it up; empty when the toolchain isn't installed
# (RUSTUP_AUTO_INSTALL=0 stops rustup from silently downloading it).
TOOLCHAIN_BIN   = $(shell p=$$(RUSTUP_AUTO_INSTALL=0 rustup which --toolchain $(RUST_TOOLCHAIN) rustc 2>/dev/null) && dirname "$$p")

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
	@printf "\n\033[2mVars: BUMP YES GH INSTALL_DIR RUST_TOOLCHAIN SEVERITY TRIVY_IMAGE GITLEAKS_IMAGE   (version $(VERSION))\033[0m\n\n"

##@ 🏗️ Build

build: ## Build the optimized binary (target/release/claude-meter)
	cargo build --release

bundle: ## Build "target/Claude Meter.app" (menu-bar only, ad-hoc signed)
	./scripts/bundle.sh

icon: ## Redraw packaging/AppIcon.icns from packaging/make-icon.swift (needs Xcode CLT)
	rm -rf $(ICONSET) && mkdir -p $(ICONSET)
	swift packaging/make-icon.swift target/icon/icon-1024.png
	@for s in 16 32 128 256 512; do \
		sips -z $$s $$s target/icon/icon-1024.png --out $(ICONSET)/icon_$${s}x$${s}.png >/dev/null || exit 1; \
		d=$$((s * 2)); \
		sips -z $$d $$d target/icon/icon-1024.png --out $(ICONSET)/icon_$${s}x$${s}@2x.png >/dev/null || exit 1; \
	done
	iconutil -c icns $(ICONSET) -o packaging/AppIcon.icns
	@echo "wrote packaging/AppIcon.icns"

widget: ## Build the desktop widget "Claude Meter Widget.app" into target/widget (needs Xcode + xcodegen)
	@[ -n "$(XCODE_DEV)" ] || { echo "❌ Xcode not found in /Applications (the Command Line Tools can't build widgets)"; exit 1; }
	@command -v xcodegen >/dev/null || { echo "❌ xcodegen missing: brew install xcodegen"; exit 1; }
	@[ -n "$(WIDGET_TEAM)" ] || { echo "❌ no Apple Development certificate in your keychain: sign in under Xcode → Settings → Accounts"; exit 1; }
	cd $(WIDGET_DIR) && xcodegen generate --quiet
	DEVELOPER_DIR="$(XCODE_DEV)" xcodebuild -project $(WIDGET_DIR)/ClaudeMeterWidget.xcodeproj \
		-scheme ClaudeMeterWidgetHost -configuration Release -derivedDataPath $(WIDGET_BUILD) \
		DEVELOPMENT_TEAM=$(WIDGET_TEAM) -allowProvisioningUpdates -quiet build

widget-install: widget ## Install the widget app into ~/Applications and open it once so macOS registers the widget
	mkdir -p "$(WIDGET_DEST)"
	rm -rf "$(WIDGET_DEST)/Claude Meter Widget.app"
	ditto "$(WIDGET_APP)" "$(WIDGET_DEST)/Claude Meter Widget.app"
	open "$(WIDGET_DEST)/Claude Meter Widget.app"
	@echo "✅ installed. Right-click the desktop → Edit Widgets → search \"Claude\". The menu bar app must be running (it writes the data)."

toolchain: ## Install the pinned Rust toolchain and both macOS targets (for dist)
	rustup toolchain install $(RUST_TOOLCHAIN) --profile minimal \
		--component clippy,rustfmt --target $(TARGET_LIST)

dist: ## Universal .app as tarball (formula) + zip (cask) + sha256s + Homebrew files in target/dist
	@[ -n "$(TOOLCHAIN_BIN)" ] || { echo "❌ Rust $(RUST_TOOLCHAIN) missing: make toolchain"; exit 1; }
	@for t in $(TARGETS); do \
		PATH="$(TOOLCHAIN_BIN):$$PATH" cargo build --release --locked --target $$t || exit 1; \
	done
	rm -rf $(DIST) && mkdir -p $(DIST)/$(PKG)
	lipo -create $(foreach t,$(TARGETS),target/$(t)/release/$(APP)) -output $(DIST)/$(APP)
	./scripts/bundle.sh $(DIST)/$(APP) "$(DIST)/$(PKG)/$(APP_NAME).app"
	cp README.md $(DIST)/$(PKG)/
	COPYFILE_DISABLE=1 tar -C $(DIST) -czf $(DIST)/$(PKG)-macos-universal.tar.gz $(PKG)
	cd $(DIST)/$(PKG) && ditto -c -k --norsrc --noextattr --noqtn --keepParent "$(APP_NAME).app" ../$(PKG)-macos-app.zip
	cd $(DIST) && for f in $(PKG)-macos-universal.tar.gz $(PKG)-macos-app.zip; do \
		shasum -a 256 $$f > $$f.sha256 || exit 1; \
	done
	@tar_sha=$$(cut -d ' ' -f 1 $(DIST)/$(PKG)-macos-universal.tar.gz.sha256); \
	zip_sha=$$(cut -d ' ' -f 1 $(DIST)/$(PKG)-macos-app.zip.sha256); \
	for f in Formula/$(APP).rb Casks/$(APP).rb; do \
		mkdir -p $(DIST)/homebrew/$$(dirname $$f); \
		sed -e "s/@VERSION@/$(VERSION)/g" -e "s/@TAR_SHA256@/$$tar_sha/" -e "s/@ZIP_SHA256@/$$zip_sha/" \
			packaging/homebrew/$$f > $(DIST)/homebrew/$$f || exit 1; \
		if grep -n '@[A-Z0-9_]*@' $(DIST)/homebrew/$$f; then echo "❌ unfilled placeholder in $$f"; exit 1; fi; \
	done
	@lipo -info "$(DIST)/$(PKG)/$(APP_NAME).app/Contents/MacOS/$(APP)"
	@ls -1 $(DIST)/*.tar.gz* $(DIST)/*.zip* $(DIST)/homebrew/*/*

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

install: bundle ## Install "Claude Meter.app" to /Applications and launch it (quits a running copy first)
	@pkill -x $(APP) 2>/dev/null && sleep 1 || true
	rm -rf "$(INSTALL_DIR)/$(APP_NAME).app" "$(INSTALL_DIR)/$(APP).app"
	ditto "$(BUNDLE)" "$(INSTALL_DIR)/$(APP_NAME).app"
	open "$(INSTALL_DIR)/$(APP_NAME).app"
	@echo "✅ installed $(INSTALL_DIR)/$(APP_NAME).app — tick Settings → Start at Login in its menu to start at login"

uninstall: ## Quit and remove the .app from /Applications and its Start at Login agent (keeps your config)
	@pkill -x $(APP) 2>/dev/null || true
	rm -rf "$(INSTALL_DIR)/$(APP_NAME).app" "$(INSTALL_DIR)/$(APP).app"
	rm -f "$(LOGIN_AGENT)"

purge: uninstall ## Uninstall and delete the config too (asks for confirmation first)
	@echo "About to delete: $(CONFIG_DIR)/"
	@printf "Proceed? [y/N] "; read ans; [ "$$ans" = "y" ] || { echo "aborted"; exit 1; }
	rm -rf "$(CONFIG_DIR)"

##@ 🏷️ Release

version: ## Print the version in Cargo.toml
	@echo $(VERSION)

rust-version: ## Print the pinned Rust toolchain used by dist and CI
	@echo $(RUST_TOOLCHAIN)

release-pr: ## Bump the version on release/vX.Y.Z off origin/main, verify, push and open a PR (BUMP=patch|minor|major|X.Y.Z)
	./scripts/release.sh pr $(BUMP)

release: ## End to end, waiting at each stage: bump PR → checks → merge → tag → Release workflow → GitHub release + Homebrew tap verified (BUMP=..., YES=1)
	./scripts/release.sh release $(BUMP)

release-watch: ## Stages 5-6 of release for the version on origin/main (or WATCH=X.Y.Z): wait for its Release workflow, verify release + tap
	./scripts/release.sh watch $(WATCH)

tag: ## After the release PR merges: tag main as vX.Y.Z and push it (CI publishes the release + tap)
	./scripts/release.sh tag
	@echo "release workflow: $(REPO_URL)/actions/workflows/release.yml"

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
.PHONY: help build bundle icon widget widget-install toolchain dist test verify lint fmt fmt-check run install uninstall purge \
	version rust-version release release-watch release-pr tag audit scan-fs scan-secrets sbom security security-full \
	clean require-docker
