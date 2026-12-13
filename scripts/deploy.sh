#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 2 || ! $2 =~ ^(0x[[:xdigit:]]+|[0-9]+)$ || ! $1 =~ ^(install|update|rollback|fetch)$ ]]; then
    echo 'Usage: bash scripts/deploy.sh <install|update|rollback|fetch> <Kindle USB location>' >&2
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

digest() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum < "$1"
    else
        shasum -a 256 < "$1"
    fi
}

verify_payload() {
    if [[ ! -s $binary ]] || ! sh scripts/check-elf.sh "$binary" >/dev/null; then
        echo 'Build the static Kindle ARMv7 release first.' >&2
        exit 1
    fi
    local index module actual
    for index in "${!modules[@]}"; do
        module=${modules[$index]}
        if [[ ! -s $module ]]; then
            echo "Build and verify the firmware-matched helpers first: $module" >&2
            exit 1
        fi
        actual=$(digest "$module")
        if [[ ${actual%% *} != "${module_hashes[$index]}" ]]; then
            echo "Refusing an unreviewed helper artifact: $module" >&2
            exit 1
        fi
    done
}

replace_remote() {
    local source=$1 remote=$2
    mtp rm --yes "$remote.next" >/dev/null 2>&1 || true
    mtp put "$source" "$remote.next" --verify
    mtp mv "$remote.next" "$remote" --replace
}

if [[ $1 == install || $1 == update ]]; then
    verify_payload
fi

if [[ $1 == install ]]; then
    mtp ls --json /extensions > "$scratch/extensions.json"
    if ! python3 -c '
import json, sys
with open(sys.argv[1]) as source:
    sys.exit(any(item["filename"].lower() == "paperdrop" for item in json.load(source)["objects"]))
' "$scratch/extensions.json"; then
        echo 'Cannot confirm that the PaperDrop extension path is unused.' >&2
        exit 1
    fi
    binary_digest=$(digest "$binary")
    printf '%s\n' "${binary_digest%% *}" > "$scratch/paperdrop.sha256"
    mtp mkdir "$extension"
    mtp mkdir "$extension/bin"
    mtp put "$binary" "$extension/bin/paperdrop" --verify
    mtp put "$scratch/paperdrop.sha256" "$extension/bin/paperdrop.sha256" --verify
    mtp put "$binary" "$extension/bin/paperdrop.app" --verify
    mtp put "$scratch/paperdrop.sha256" "$extension/bin/paperdrop.app.sha256" --verify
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
    echo 'Unplug USB, then select PaperDrop → Launch PaperDrop in KUAL.'
elif [[ $1 == update ]]; then
    active=$extension/bin/paperdrop.app
    previous=$extension/bin/paperdrop.app.previous
    next=$extension/bin/paperdrop.app.next
    binary_digest=$(digest "$binary")
    printf '%s\n' "${binary_digest%% *}" > "$scratch/paperdrop.app.sha256"
    backup_source=$active
    if ! { mtp get "$active" "$scratch/old-app" && mtp get "$active.sha256" "$scratch/old-app.sha256"; }; then
        # Bootstrap the separate UI slot from an existing diagnostic install.
        backup_source=$extension/bin/paperdrop
        mtp get "$backup_source" "$scratch/old-app"
        mtp get "$backup_source.sha256" "$scratch/old-app.sha256"
    fi
    old_digest=$(digest "$scratch/old-app")
    expected_old=$(cat "$scratch/old-app.sha256")
    if [[ ! $expected_old =~ ^[0-9a-f]{64}$ || ${old_digest%% *} != "$expected_old" ]]; then
        echo 'The installed UI binary does not match its checksum; update refused.' >&2
        exit 1
    fi
    # Kindle MTP can reject large remote copies; upload the verified backup instead.
    replace_remote "$scratch/old-app" "$previous"
    replace_remote "$scratch/old-app.sha256" "$previous.sha256"
    mtp get "$previous" "$scratch/previous-app"
    cmp "$scratch/old-app" "$scratch/previous-app"
    mtp rm --yes "$next" >/dev/null 2>&1 || true
    mtp rm --yes "$next.sha256" >/dev/null 2>&1 || true
    mtp put "$binary" "$next" --verify
    mtp put "$scratch/paperdrop.app.sha256" "$next.sha256" --verify
    # Update the checksum first: an interrupted activation fails closed.
    mtp mv "$next.sha256" "$active.sha256" --replace
    mtp mv "$next" "$active" --replace
    mtp get "$active" "$scratch/activated-app"
    activated_digest=$(digest "$scratch/activated-app")
    [[ ${activated_digest%% *} == "${binary_digest%% *}" ]]
    replace_remote "$bundle/bin/run.sh" "$extension/bin/run.sh"
    replace_remote "$bundle/bin/status.sh" "$extension/bin/status.sh"
    replace_remote "$bundle/menu.json" "$extension/menu.json"
    echo 'UI updated. The previous UI and original diagnostic binary were retained.'
elif [[ $1 == rollback ]]; then
    active=$extension/bin/paperdrop.app
    previous=$extension/bin/paperdrop.app.previous
    rolled_back=$extension/bin/paperdrop.app.rolled-back
    mtp get "$previous" "$scratch/rollback-app"
    mtp get "$previous.sha256" "$scratch/rollback-app.sha256"
    rollback_digest=$(digest "$scratch/rollback-app")
    expected_rollback=$(cat "$scratch/rollback-app.sha256")
    if [[ ! $expected_rollback =~ ^[0-9a-f]{64}$ || ${rollback_digest%% *} != "$expected_rollback" ]]; then
        echo 'The retained UI binary does not match its checksum; rollback refused.' >&2
        exit 1
    fi
    mtp get "$active" "$scratch/replaced-app"
    mtp get "$active.sha256" "$scratch/replaced-app.sha256"
    replaced_digest=$(digest "$scratch/replaced-app")
    expected_replaced=$(cat "$scratch/replaced-app.sha256")
    if [[ ! $expected_replaced =~ ^[0-9a-f]{64}$ || ${replaced_digest%% *} != "$expected_replaced" ]]; then
        echo 'The active UI binary does not match its checksum; rollback refused.' >&2
        exit 1
    fi
    replace_remote "$scratch/replaced-app" "$rolled_back"
    replace_remote "$scratch/replaced-app.sha256" "$rolled_back.sha256"
    replace_remote "$scratch/rollback-app" "$active"
    replace_remote "$scratch/rollback-app.sha256" "$active.sha256"
    mtp get "$active" "$scratch/restored-app"
    restored_digest=$(digest "$scratch/restored-app")
    [[ ${restored_digest%% *} == "$expected_rollback" ]]
    echo 'Previous UI restored. All diagnostic, previous, and replaced UI binaries remain available.'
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
