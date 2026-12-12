#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

# ring builds freestanding ARM C and assembly. Rust supplies the musl CRT.
export CC_armv7_unknown_linux_musleabihf="${PAPERDROP_ARM_CC:?Use nix develop to build for Kindle}"
export AR_armv7_unknown_linux_musleabihf="${PAPERDROP_ARM_AR:?Use nix develop to build for Kindle}"
export CFLAGS_armv7_unknown_linux_musleabihf=-march=armv7-a

cargo build --locked --release --target armv7-unknown-linux-musleabihf
sh scripts/check-elf.sh target/armv7-unknown-linux-musleabihf/release/paperdrop
