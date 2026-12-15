#!/bin/sh
# Builds the phone release tarball: NtfyCtrl-Linux-<version>-aarch64-alpine.tar.gz
# (ntfyctrl, ntfyctrld, icon, desktop entry, systemd user unit, install.sh).
set -eu
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sh scripts/build-phone.sh --release -p ntfyctrl -p ntfyctrld
R=target/release-pkg/NtfyCtrl-Linux-$V-aarch64-alpine
rm -rf "$R"; mkdir -p "$R"
cp target/aarch64-unknown-linux-musl/release/ntfyctrl target/aarch64-unknown-linux-musl/release/ntfyctrld "$R/"
cp data/com.vknxworks.NtfyCtrl.desktop data/ntfyctrl.service data/com.vknxworks.NtfyCtrl.metainfo.xml data/icons/com.vknxworks.NtfyCtrl.png LICENSE "$R/"
cp scripts/install.sh.in "$R/install.sh"
chmod +x "$R/install.sh"
tar -czf "$R.tar.gz" -C target/release-pkg "$(basename "$R")"
sha256sum "$R.tar.gz" | sed 's# .*/#  #' > "$R.tar.gz.sha256"
echo "$R.tar.gz"
