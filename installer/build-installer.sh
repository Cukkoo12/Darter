#!/bin/sh
# Builds darter.exe for Windows and the installer, from Linux.
# Needs: rustup target x86_64-pc-windows-gnu, gcc-mingw-w64-x86-64, nsis.
set -e
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
cargo build --release --target x86_64-pc-windows-gnu
makensis -V2 -DVERSION="$VERSION" installer/darter.nsi
echo "installer/Darter-Setup-$VERSION.exe"
