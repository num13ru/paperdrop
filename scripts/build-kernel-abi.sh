#!/usr/bin/env bash
# Prepare only the external-module ABI environment. No kernel image or device I/O.
set -euo pipefail

if [[ $# != 7 ]]; then
    echo 'Usage: bash scripts/build-kernel-abi.sh <kernel-source> <target-config> <cross-prefix> <new-output-dir> <stock-kernel-image> <stock-driver> <reference-bin>' >&2
    exit 2
fi

source_dir=$(realpath "$1")
config=$(realpath "$2")
cross_prefix=$3
output=$4
kernel_image=$(realpath "$5")
stock_driver=$(realpath "$6")
reference_bin=$(realpath "$7")
repo_root=$(realpath "$(dirname "${BASH_SOURCE[0]}")/..")

if [[ $(uname -s) != Linux || ! -f $source_dir/Makefile ]]; then
    echo 'Use a Linux build environment and the extracted Amazon kernel source.' >&2
    exit 1
fi

expected_config=c58b82b58c8bdc9d49c6fa6a0f7fdc8ec3acb0e2e5dc4dd7fe251ced2be743aa
actual_config=$(sha256sum < "$config")
if [[ ${actual_config%% *} != "$expected_config" ]]; then
    echo 'Target config checksum differs from the recorded PW6 5.17.1.0.4 configuration.' >&2
    exit 1
fi
compiler=$("${cross_prefix}gcc" --version)
linker=$("${cross_prefix}ld" --version)
if [[ $compiler != *'Arm GNU Toolchain 11.3.Rel1) 11.3.1 20220712'* ||
      $linker != *'Arm GNU Toolchain 11.3.Rel1) 2.38.20220708'* ]]; then
    echo 'Use Arm GNU 11.3.Rel1 to match the target compiler and linker.' >&2
    exit 1
fi

# The Amazon archive omits this sourced declaration. Add only the reviewed
# tristate shim needed for Kconfig; do not otherwise alter the source snapshot.
cfa_source=$repo_root/native/pw6-5.17.1.0.4/cfa.Kconfig
cfa_target=$source_dir/drivers/misc/mediatek/cfa/Kconfig
if [[ -e $cfa_target ]]; then
    if ! cmp -s "$cfa_source" "$cfa_target"; then
        echo 'The kernel source contains an unreviewed CFA Kconfig.' >&2
        exit 1
    fi
else
    mkdir -p "$(dirname "$cfa_target")"
    cp -- "$cfa_source" "$cfa_target"
fi

mkdir -- "$output"
output=$(realpath "$output")
cp -- "$config" "$output/.config"
kernel_make() {
    make -C "$source_dir" O="$output" ARCH=arm CROSS_COMPILE="$cross_prefix" LOCALVERSION= "$@"
}
kernel_make olddefconfig
if ! diff -u "$config" "$output/.config"; then
    echo 'Kconfig regenerated different settings. Review the build environment before using its ABI.' >&2
    exit 1
fi
release=$(kernel_make -s kernelrelease)
if [[ $release != 5.15.41-lab126 ]]; then
    printf 'Unexpected kernel release %s\n' "$release" >&2
    exit 1
fi
kernel_make -j "${PAPERDROP_KERNEL_JOBS:-4}" modules_prepare

# CONFIG_MODVERSIONS needs actual exports. Recover only the 63 required records
# from the checksummed running-kernel image instead of building vmlinux.
python3 "$repo_root/scripts/audit-helper-abi.py" \
    "$stock_driver" "$reference_bin" --kernel-image "$kernel_image" \
    --write-symvers "$output/Module.symvers" > "$output/helper-abi.txt"
test -s "$output/Module.symvers"
sha256sum "$output/Module.symvers"
