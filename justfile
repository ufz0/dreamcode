# dreamcode build tasks
#
# Requires: just (brew install just), rustup.
# Note: cross-linking Linux/Windows binaries from macOS may need a cross
# toolchain (e.g. cross) or a CI runner; the release workflow in
# .github/workflows builds all six targets authoritatively.

set shell := ["bash", "-uc"]

targets := "x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu x86_64-apple-darwin aarch64-apple-darwin x86_64-pc-windows-msvc aarch64-pc-windows-msvc"

# Add all six Rust targets
targets-add:
    rustup target add {{targets}}

# Build release binaries for all six targets
build-all: targets-add
    #!/usr/bin/env bash
    set -euo pipefail
    for t in {{targets}}; do
        echo "==> Building $$t"
        cargo build --release --target "$$t"
    done

# Linux x86_64
build-linux-x86:
    rustup target add x86_64-unknown-linux-gnu
    cargo build --release --target x86_64-unknown-linux-gnu

# Linux arm64
build-linux-arm:
    rustup target add aarch64-unknown-linux-gnu
    cargo build --release --target aarch64-unknown-linux-gnu

# macOS x86_64
build-macos-x86:
    rustup target add x86_64-apple-darwin
    cargo build --release --target x86_64-apple-darwin

# macOS arm64
build-macos-arm:
    rustup target add aarch64-apple-darwin
    cargo build --release --target aarch64-apple-darwin

# Windows x86_64
build-windows-x86:
    rustup target add x86_64-pc-windows-msvc
    cargo build --release --target x86_64-pc-windows-msvc

# Windows arm64
build-windows-arm:
    rustup target add aarch64-pc-windows-msvc
    cargo build --release --target aarch64-pc-windows-msvc

# Check formatting and lints the way CI does
check:
    cargo fmt --all -- --check
    cargo clippy --all-targets -- -D warnings
