# Task runner. `just` lists the recipes; `just check` is what a commit has to pass.
# Homebrew's rustup is keg-only, so the toolchain shims are put on PATH here.

set shell := ["zsh", "-euo", "pipefail", "-c"]
export PATH := "/opt/homebrew/opt/rustup/bin:" + env("PATH")

# `--disable-sandbox` lets SwiftPM run inside sandboxed shells and agents.
swift_flags := env("SWIFT_BUILD_FLAGS", "--disable-sandbox")
service_dir := "macos-calendar-service"
prefix      := env("PREFIX", env("HOME") + "/.local")

# Everything a commit must pass: formatting, lints, tests, docs, dependency policy.
default: check

# Format in place.
fmt:
    cargo fmt

# Formatting as a check (no changes).
fmt-check:
    cargo fmt --check

# Clippy over all targets; every warning is an error here, the lint table lives in Cargo.toml.
lint:
    cargo clippy --release --all-targets -- -D warnings

# Apply the lint and formatting fixes clippy and rustfmt can do on their own.
fix:
    cargo clippy --release --all-targets --fix --allow-dirty --allow-staged
    cargo fmt

# The debug EventKit helper that the IPC tests talk to.
swift-debug:
    cd {{service_dir}} && swift build {{swift_flags}}

# Tests through nextest (one process per test, better output); falls back to `cargo test`.
test *ARGS: swift-debug
    export AGENDR_SERVICE="$PWD/{{service_dir}}/.build/debug/agendr-service"; \
    if command -v cargo-nextest >/dev/null; then cargo nextest run --release {{ARGS}}; else cargo test --release {{ARGS}}; fi

# Re-render the insta snapshots (tests/snapshots) and accept them.
snapshots: swift-debug
    INSTA_UPDATE=always cargo test --release

# Lint of the Swift helper (swift-format, configuration in .swift-format).
swift-lint:
    swift format lint --strict --recursive {{service_dir}}/Sources {{service_dir}}/Package.swift

# Line coverage summary per file (needs cargo-llvm-cov: `brew install cargo-llvm-cov`).
coverage: swift-debug
    AGENDR_SERVICE="$PWD/{{service_dir}}/.build/debug/agendr-service" cargo llvm-cov --release --all-targets --summary-only

# Line coverage as an HTML report in target/llvm-cov/html, opened in the browser.
coverage-html: swift-debug
    AGENDR_SERVICE="$PWD/{{service_dir}}/.build/debug/agendr-service" cargo llvm-cov --release --all-targets --html --open

# rustdoc over the whole crate, warnings fatal (broken links, bad code blocks).
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --document-private-items

# Licenses, advisories, duplicate versions and sources, see deny.toml.
deny:
    cargo deny check

# What `cargo update` would change.
outdated:
    cargo update --dry-run --verbose 2>&1 | grep -E '^\s*(Updating|Unchanged)' || true

# The full gate.
check: fmt-check lint swift-lint test doc deny

# Release build of both parts; the helper is staged beside target/release/agendr.
build:
    cargo build --release
    cd {{service_dir}} && swift build -c release {{swift_flags}}
    cp {{service_dir}}/.build/release/agendr-service target/release/agendr-service

# Build and start the TUI.
run *ARGS: build
    ./target/release/agendr {{ARGS}}

# Health check of config, cache, helper and Calendar permission.
doctor: build
    ./target/release/agendr doctor

# Install into a prefix (default ~/.local): bin/agendr and libexec/agendr/agendr-service.
install: build
    install -d "{{prefix}}/bin" "{{prefix}}/libexec/agendr"
    install -m 755 target/release/agendr "{{prefix}}/bin/agendr"
    install -m 755 target/release/agendr-service "{{prefix}}/libexec/agendr/agendr-service"

# Remove what `just install` put into the prefix.
uninstall:
    rm -f "{{prefix}}/bin/agendr" "{{prefix}}/libexec/agendr/agendr-service"
    rmdir "{{prefix}}/libexec/agendr" 2>/dev/null || true

# Remove the Rust and Swift build output.
clean:
    cargo clean
    cd {{service_dir}} && swift package clean

# Install the git pre-commit hook (fmt + clippy on every commit).
hooks:
    git config core.hooksPath .githooks
    @echo "pre-commit hook active; 'git config --unset core.hooksPath' turns it off"

# ---------------------------------------------------------------------------------------------
# Release (Codeberg, curl installer, Homebrew tap). No CI: everything runs here. `just release`
# needs CODEBERG_TOKEN and the sibling checkout ../homebrew-tap.
# Postponed: no release before Q1 2027 (AGENTS.md, "Release").

owner     := "webgefrickel"
repo      := "agendr"
bin       := "agendr"
version   := `PATH="/opt/homebrew/opt/rustup/bin:$PATH" cargo metadata --no-deps --format-version 1 | jq -r '.packages[0].version'`
tag       := "v" + version
asset     := bin + "-macos.tar.gz"
api       := "https://codeberg.org/api/v1/repos/" + owner + "/" + repo
tap_dir   := "../homebrew-tap"
stage     := "dist/stage"

# The archive is a prefix (bin/, libexec/agendr/) with LICENSE, README.md and its checksum. Both
# binaries are universal (Apple Silicon + Intel), ad-hoc signed, Rust in the `dist` profile.
# Universal ad-hoc signed binaries, packed as a prefix archive with its checksum.
dist:
    cargo build --profile dist --target aarch64-apple-darwin
    cargo build --profile dist --target x86_64-apple-darwin
    cd {{service_dir}} && swift build -c release --arch arm64 --arch x86_64 {{swift_flags}}
    rm -rf {{stage}} && mkdir -p {{stage}}/bin {{stage}}/libexec/agendr
    lipo -create -output {{stage}}/bin/{{bin}} \
      target/aarch64-apple-darwin/dist/{{bin}} \
      target/x86_64-apple-darwin/dist/{{bin}}
    # SwiftPM builds both architectures into one binary at its release bin path.
    cp "$(cd {{service_dir}} && swift build -c release --arch arm64 --arch x86_64 {{swift_flags}} --show-bin-path)/agendr-service" \
      {{stage}}/libexec/agendr/agendr-service
    codesign -s - -f {{stage}}/bin/{{bin}} {{stage}}/libexec/agendr/agendr-service
    {{stage}}/bin/{{bin}} --version | grep -qx '{{bin}} {{version}}'
    cp LICENSE README.md {{stage}}/
    tar -czf dist/{{asset}} -C {{stage}} bin libexec LICENSE README.md
    shasum -a 256 dist/{{asset}} | cut -d' ' -f1 > dist/{{asset}}.sha256
    @echo "dist/{{asset}} ($(lipo -archs {{stage}}/bin/{{bin}})) sha256 $(cat dist/{{asset}}.sha256)"

# Fill both templates into dist/ without touching any other repo (to inspect before a release).
render: dist
    #!/bin/sh
    set -eu
    sha=$(cat dist/{{asset}}.sha256)
    for t in {{bin}}.rb install.sh; do
      sed -e "s/@VERSION@/{{version}}/g" -e "s/@SHA256@/$sha/g" packaging/$t.in > dist/$t
    done
    sh -n dist/install.sh && ruby -c dist/{{bin}}.rb >/dev/null && echo "dist/{{bin}}.rb, dist/install.sh ok"

# Refuses a dirty tree or an existing tag.
# Tag, create the Codeberg release, upload the archive and install.sh.
publish: render
    #!/bin/sh
    set -eu
    : "${CODEBERG_TOKEN:?export CODEBERG_TOKEN first (Codeberg > Settings > Applications)}"
    [ -z "$(git status --porcelain)" ] || { echo "commit everything first"; exit 1; }
    ! git rev-parse -q --verify "refs/tags/{{tag}}" >/dev/null || { echo "{{tag}} exists"; exit 1; }
    git tag {{tag}} && git push origin {{tag}}
    id=$(curl -fsS -X POST "{{api}}/releases" \
      -H "Authorization: token $CODEBERG_TOKEN" \
      -H "Content-Type: application/json" \
      -d '{"tag_name":"{{tag}}","name":"{{tag}}"}' | jq -er .id)
    for file in {{asset}} install.sh; do
      curl -fsS -X POST "{{api}}/releases/$id/assets?name=$file" \
        -H "Authorization: token $CODEBERG_TOKEN" \
        -F "attachment=@dist/$file" >/dev/null
    done
    echo "Published {{tag}}"

# The Homebrew formula in the tap repo, filled from packaging/agendr.rb.in.
tap:
    #!/bin/sh
    set -eu
    [ -d "{{tap_dir}}/.git" ] || { echo "clone homebrew-tap next to this repo first"; exit 1; }
    mkdir -p {{tap_dir}}/Formula
    cp dist/{{bin}}.rb {{tap_dir}}/Formula/{{bin}}.rb
    cd {{tap_dir}} && git add -A && git commit -m "{{bin}} {{version}}" && git push

# Full release: the gate, then the Codeberg release and the tap.
release: check publish tap
