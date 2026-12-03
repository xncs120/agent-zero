#!/usr/bin/env bash
# Builds the Windows program from WSL and puts it in release/.
set -e
. "$HOME/.local/winbuild-env.sh"
cd "$(dirname "$0")"
npm run tauri build -- --runner cargo-xwin --target x86_64-pc-windows-msvc --no-bundle "$@"
mkdir -p release
cp target/x86_64-pc-windows-msvc/release/agent-zero.exe release/
echo
echo "Windows program: $(wslpath -w release/agent-zero.exe)"
