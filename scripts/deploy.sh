#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 2 || ! $2 =~ ^(0x[[:xdigit:]]+|[0-9]+)$ || ! $1 =~ ^(install|fetch)$ ]]; then
    echo 'Usage: bash scripts/deploy.sh <install|fetch> <Kindle USB location>' >&2
    exit 2
fi
location=$2
cd "$(dirname "${BASH_SOURCE[0]}")/.."

extension=/extensions/paperdrop
bundle=kindle-extension/paperdrop
binary=target/armv7-unknown-linux-musleabihf/release/paperdrop
modules=(
    artifacts/hardware/milestone-2b/target-build/rx-helper/kodrop_rx_probe.ko
    artifacts/hardware/milestone-2b/target-build/tx-helper/kodrop_tx_probe.ko
)
module_hashes=(
    ab4ce79ee6d5a000dbe4098a6064eeb6a66f594cc6aac2caf6121373856cbc5c
    1004b520cef8884503bf855f832724821df06cb40b02ca9fe65ea7f11fa193c3
)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

mtp() {
    local action=$1
    shift
    mtp-rs "$action" --location "$location" "$@"
}

if [[ $1 == install ]]; then
    if [[ ! -s $binary ]] || ! sh scripts/check-elf.sh "$binary" >/dev/null; then
        echo 'Build the static Kindle ARMv7 release first.' >&2
        exit 1
    fi
    for index in "${!modules[@]}"; do
        module=${modules[$index]}
        if [[ ! -s $module ]]; then
            echo "Build and verify the firmware-matched helpers first: $module" >&2
            exit 1
        fi
        if command -v sha256sum >/dev/null 2>&1; then
            digest=$(sha256sum < "$module")
        else
            digest=$(shasum -a 256 < "$module")
        fi
        if [[ ${digest%% *} != "${module_hashes[$index]}" ]]; then
            echo "Refusing an unreviewed helper artifact: $module" >&2
            exit 1
        fi
    done
    mtp ls --json /extensions > "$scratch/extensions.json"
    if ! python3 -c '
import json, sys
with open(sys.argv[1]) as source:
    sys.exit(any(item["filename"].lower() == "paperdrop" for item in json.load(source)["objects"]))
' "$scratch/extensions.json"; then
        echo 'Cannot confirm that the PaperDrop extension path is unused.' >&2
        exit 1
    fi
    if command -v sha256sum >/dev/null 2>&1; then
        digest=$(sha256sum < "$binary")
    else
        digest=$(shasum -a 256 < "$binary")
    fi
    printf '%s\n' "${digest%% *}" > "$scratch/paperdrop.sha256"
    mtp mkdir "$extension"
    mtp mkdir "$extension/bin"
    mtp put "$binary" "$extension/bin/paperdrop" --verify
    mtp put "$scratch/paperdrop.sha256" "$extension/bin/paperdrop.sha256" --verify
    mtp put "$bundle/bin/run.sh" "$extension/bin/run.sh" --verify
    mtp put "$bundle/bin/status.sh" "$extension/bin/status.sh" --verify
    for module in "${modules[@]}"; do
        mtp put "$module" "$extension/bin/${module##*/}" --verify
    done
    mtp put licenses/kernel-modules-GPL-2.0.txt "$extension/KERNEL-MODULES-LICENSE.txt" --verify
    mtp put licenses/kodrop-backend-MIT.txt "$extension/KODROP-BACKEND-LICENSE.txt" --verify
    mtp put vendor/owly-airdrop/LICENSE "$extension/OWLY-LICENSE.txt" --verify
    mtp put "$bundle/receive.json" "$extension/bin/receive.json" --verify
    mtp put "$bundle/config.xml" "$extension/config.xml" --verify
    mtp put "$bundle/menu.json" "$extension/menu.json" --verify
    echo 'Unplug USB, then select PaperDrop → Check capabilities in KUAL.'
else
    data=/paperdrop
    mtp get "$data/latest-run.txt" "$scratch/latest-run.txt"
    run=$(cat "$scratch/latest-run.txt")
    if [[ ! $run =~ ^run\.[[:alnum:]]{6}$ ]]; then
        echo 'Invalid PaperDrop run marker.' >&2
        exit 1
    fi
    mtp get "$data/$run/report.log" "$scratch/report.log"
    mtp get "$data/$run/status.txt" "$scratch/status.txt"
    mkdir -p artifacts/hardware
    destination=$(mktemp -d "artifacts/hardware/$run.XXXXXX")
    cp "$scratch/report.log" "$scratch/status.txt" "$destination/"
    printf 'Saved evidence in %s\n' "$destination"
    grep -Fxq 'exit=0' "$destination/status.txt"
fi
