#!/usr/bin/env bash
# Build and verify PW6 helpers offline. Never deploys or loads kernel modules.
set -euo pipefail

if [[ $# != 4 ]]; then
    echo 'Usage: bash scripts/build-native.sh <prepared-kernel-output> <cross-prefix> <stock-driver> <new-helper-output>' >&2
    exit 2
fi

kernel_output=$(realpath "$1")
cross_prefix=$2
stock_driver=$(realpath "$3")
output=$4
repo_root=$(realpath "$(dirname "${BASH_SOURCE[0]}")/..")
if [[ $(uname -s) != Linux || ! -s $kernel_output/Module.symvers ||
      ! -f $kernel_output/include/generated/autoconf.h ]]; then
    echo 'Use the Linux external-module environment produced by build-kernel-abi.sh.' >&2
    exit 1
fi
mkdir -- "$output"
output=$(realpath "$output")
mkdir -- "$output/rx-helper" "$output/tx-helper"
cp -- "$repo_root/native/rx-helper/Makefile" \
    "$repo_root/native/rx-helper/kodrop_rx_probe.c" "$output/rx-helper/"
cp -- "$repo_root/native/tx-helper/Makefile" \
    "$repo_root/native/tx-helper/kodrop_tx_probe.c" \
    "$repo_root/native/tx-helper/vendor_guards.h" "$output/tx-helper/"

kernel_module_make() {
    make -C "$kernel_output/source" O="$kernel_output" ARCH=arm \
        CROSS_COMPILE="$cross_prefix" LOCALVERSION= -j "${PAPERDROP_KERNEL_JOBS:-4}" "$@"
}
kernel_module_make M="$output/rx-helper" modules
kernel_module_make M="$output/tx-helper" modules

python3 "$repo_root/native/rx-helper/verify_probe.py" "$stock_driver" \
    "$output/rx-helper/kodrop_rx_probe.ko" "$kernel_output" > "$output/rx-verification.json"
python3 "$repo_root/native/tx-helper/verify_probe.py" "$stock_driver" \
    "$output/tx-helper/kodrop_tx_probe.ko" "$kernel_output" > "$output/tx-verification.json"
(
    cd "$output"
    sha256sum rx-helper/kodrop_rx_probe.ko tx-helper/kodrop_tx_probe.ko > SHA256SUMS
    cat SHA256SUMS
)
