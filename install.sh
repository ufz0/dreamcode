#!/usr/bin/env bash
# install.sh — build dreamcode for the current OS/architecture and install
# it as the  dream  command in  ~/.local/bin.
#
# Re-running the script rebuilds and replaces the installed binary, so it
# also updates an existing installation.
set -euo pipefail

cd "$(dirname "$0")"

INSTALL_DIR="$HOME/.local/bin"
BIN_NAME="dream"
TARGET_BIN="$INSTALL_DIR/$BIN_NAME"

# 1. Detect OS and architecture, pick the matching Rust target.
OS="$(uname -s)"
ARCH="$(uname -m)"
EXE_SUFFIX=""

case "$OS" in
    Darwin)
        case "$ARCH" in
            arm64)  TARGET="aarch64-apple-darwin" ;;
            x86_64) TARGET="x86_64-apple-darwin" ;;
            *) echo "Unsupported macOS architecture: $ARCH" >&2; exit 1 ;;
        esac
        ;;
    Linux)
        case "$ARCH" in
            x86_64)        TARGET="x86_64-unknown-linux-gnu" ;;
            aarch64|arm64) TARGET="aarch64-unknown-linux-gnu" ;;
            *) echo "Unsupported Linux architecture: $ARCH" >&2; exit 1 ;;
        esac
        ;;
    MINGW*|MSYS*|CYGWIN*)
        TARGET="x86_64-pc-windows-msvc"
        BIN_NAME="dream.exe"
        TARGET_BIN="$INSTALL_DIR/$BIN_NAME"
        EXE_SUFFIX=".exe"
        ;;
    *)
        echo "Unsupported OS: $OS" >&2; exit 1 ;;
esac

echo "==> Detected $OS $ARCH -> Rust target: $TARGET"

# 2. Compile for that target.
rustup target add "$TARGET"
cargo build --release --target "$TARGET"

SOURCE_BIN="target/$TARGET/release/dreamcode$EXE_SUFFIX"

# 3. Install or update the executable.
mkdir -p "$INSTALL_DIR"
if [ -e "$TARGET_BIN" ]; then
    echo "==> Updating existing installation: $TARGET_BIN"
fi
cp "$SOURCE_BIN" "$TARGET_BIN"
chmod +x "$TARGET_BIN"
echo "==> Installed $TARGET_BIN"

# 4. Make sure ~/.local/bin is on PATH.
case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *)
        case "$SHELL" in
            */zsh)  RC="$HOME/.zshrc" ;;
            */bash) RC="$HOME/.bashrc" ;;
            *)      RC="$HOME/.profile" ;;
        esac
        echo "==> Adding $INSTALL_DIR to PATH in $RC"
        printf '\nexport PATH="$HOME/.local/bin:$PATH"\n' >> "$RC"
        echo "    Restart your shell or run: source \"$RC\""
        ;;
esac

echo "==> Done. Run  dream  to start dreamcode."
