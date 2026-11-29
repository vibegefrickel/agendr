# The task runner. `just` lists the recipes. `just check` is the gate that a commit must pass.
# Homebrew's rustup is keg-only, so this file puts the toolchain shims on PATH.

set shell := ["zsh", "-euo", "pipefail", "-c"]
export PATH := "/opt/homebrew/opt/rustup/bin:" + env("PATH")

# `--disable-sandbox` lets SwiftPM run inside sandboxed shells and agents.
swift_flags := env("SWIFT_BUILD_FLAGS", "--disable-sandbox")
service_dir := "macos-calendar-service"
prefix := env("PREFIX", env("HOME") + "/.local")

# The build profile of the test runs: `--release` here, empty in an app that tests in debug.
test_profile := "--release"

# Everything a commit must pass: formatting, lints, tests, docs, dependency policy.
default: check

# Format in place.
fmt:
    cargo fmt

# Report the files that rustfmt wants to change, and change nothing.
fmt-check:
    cargo fmt --check

# Clippy over all targets. The lint table lives in Cargo.toml. Every warning is an error here through
# `CARGO_BUILD_WARNINGS=deny`, which changes no compiler flag, so rust-analyzer and the gate share
# their artifacts.
lint:
    CARGO_BUILD_WARNINGS=deny cargo clippy --release --all-targets

# Apply the lint and formatting fixes clippy and rustfmt can do on their own.
fix:
    cargo clippy --release --all-targets --fix --allow-dirty --allow-staged
    cargo fmt

# The debug EventKit helper that the IPC tests talk to.
swift-debug:
    cd {{ service_dir }} && swift build {{ swift_flags }}

# Tests through nextest (one process per test). Without nextest, it runs `cargo test`.
test *ARGS: swift-debug
    export AGENDR_SERVICE="$PWD/{{ service_dir }}/.build/debug/agendr-service"; \
    if command -v cargo-nextest >/dev/null; then CARGO_BUILD_WARNINGS=deny cargo nextest run --release {{ ARGS }}; else CARGO_BUILD_WARNINGS=deny cargo test --release {{ ARGS }}; fi

# The opt-in live tests against a temporary calendar in the real EventKit store. They delete the
# calendar at the end. The first run can show the macOS permission prompt.
live-test: swift-debug
    AGENDR_SERVICE="$PWD/{{ service_dir }}/.build/debug/agendr-service" AGENDR_LIVE_CALENDAR_TEST=1 cargo test --release --test eventkit_live -- --ignored --nocapture --test-threads=1

# The doc tests, which nextest does not run.
doc-test:
    CARGO_BUILD_WARNINGS=deny cargo test --doc --release

# Re-render the insta snapshots (tests/snapshots) and accept them.
snapshots: swift-debug
    INSTA_UPDATE=always cargo test --release

# Lint of the Swift helper (swift-format, configuration in .swift-format).
swift-lint:
    swift format lint --strict --recursive {{ service_dir }}/Sources {{ service_dir }}/Package.swift

# Line coverage summary per file (needs cargo-llvm-cov: `brew install cargo-llvm-cov`).
coverage: swift-debug
    AGENDR_SERVICE="$PWD/{{ service_dir }}/.build/debug/agendr-service" cargo llvm-cov --release --all-targets --summary-only

# Line coverage as an HTML report in target/llvm-cov/html, opened in the browser.
coverage-html: swift-debug
    AGENDR_SERVICE="$PWD/{{ service_dir }}/.build/debug/agendr-service" cargo llvm-cov --release --all-targets --html --open

# rustdoc over the whole crate. A broken link or a bad code block is an error.
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --document-private-items

# Licenses, advisories, duplicate versions and sources, see deny.toml.
deny:
    cargo deny check

# The crates that `cargo update` will change.
outdated:
    cargo update --dry-run --verbose 2>&1 | grep -E '^\s*(Updating|Unchanged)' || true

# The full gate. `audit` runs the nextest suite through cargo insta, so `check` has no separate
# `test` step and runs the suite once.
check: fmt-check lint swift-lint audit doc-test doc deny

# The checks outside cargo, one text in every repository: the TOML format, the justfile format,
# the spelling, the unused dev-dependencies, the shell scripts when the repository has some, and
# every test with the orphan snapshots when the repository uses insta. The tools come from the
# Brewfile of the dotfiles: taplo, typos-cli, cargo-shear, shellcheck, shfmt, cargo-insta. Part of
# `check`, in place of `test` when the repository uses insta, so the suite runs once.
# agendr: `swift-debug` builds the debug helper first. The helper search of the tests finds it in
# `macos-calendar-service/.build/debug`.
audit: swift-debug
    taplo fmt --check
    just --fmt --check --unstable
    typos
    cargo shear
    scripts=$(git ls-files '*.sh' | while read -r f; do if [ -f "$f" ]; then print -r -- "$f"; fi; done); if [ -n "$scripts" ]; then shellcheck -S warning ${=scripts}; shfmt -d -i 2 ${=scripts}; fi
    if grep -q '^insta' Cargo.toml; then CARGO_BUILD_WARNINGS=deny cargo insta test {{ test_profile }} --test-runner nextest --all-targets --unreferenced=reject; fi

# Release build of both parts. The build puts the helper beside target/release/agendr.
build:
    cargo build --release
    cd {{ service_dir }} && swift build -c release {{ swift_flags }}
    cp {{ service_dir }}/.build/release/agendr-service target/release/agendr-service

# Build and start the TUI.
run *ARGS: build
    ./target/release/agendr {{ ARGS }}

# `agendr doctor`: the state of the config, the cache, the helper and the Calendar permission.
doctor: build
    ./target/release/agendr doctor

# Install into a prefix (default ~/.local): bin/agendr and libexec/agendr/agendr-service.
install: build
    install -d "{{ prefix }}/bin" "{{ prefix }}/libexec/agendr"
    install -m 755 target/release/agendr "{{ prefix }}/bin/agendr"
    install -m 755 target/release/agendr-service "{{ prefix }}/libexec/agendr/agendr-service"

# Remove what `just install` put into the prefix.
uninstall:
    rm -f "{{ prefix }}/bin/agendr" "{{ prefix }}/libexec/agendr/agendr-service"
    rmdir "{{ prefix }}/libexec/agendr" 2>/dev/null || true

# Remove the Rust and Swift build output.
clean:
    cargo clean
    cd {{ service_dir }} && swift package clean
