#!/usr/bin/env bash
set -euo pipefail

if [[ $# == 1 && $1 == verify ]]; then
    location=
elif [[ $# == 2 && $2 =~ ^(0x[[:xdigit:]]+|[0-9]+)$ && $1 =~ ^(install|update|rollback|fetch)$ ]]; then
    location=$2
else
    echo 'Usage: bash scripts/deploy.sh <install|update|rollback|fetch> <Kindle USB location>' >&2
    echo '       bash scripts/deploy.sh verify' >&2
    exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")/.."

extension=/extensions/paperdrop
bundle=kindle-extension/paperdrop
binary=target/armv7-unknown-linux-musleabihf/release/paperdrop
modules=(
    artifacts/hardware/milestone-2b/target-build/rx-helper/kodrop_rx_probe.ko
    artifacts/hardware/milestone-2b/target-build/tx-helper/kodrop_tx_probe.ko
)
settings=$bundle/receive.json
kernel_license=licenses/kernel-modules-GPL-2.0.txt
backend_license=licenses/kodrop-backend-MIT.txt
owly_license=vendor/owly-airdrop/LICENSE
if [[ ! -d kindle-extension ]]; then
    bundle=extensions/paperdrop
    binary=$bundle/bin/paperdrop
    modules=("$bundle/bin/kodrop_rx_probe.ko" "$bundle/bin/kodrop_tx_probe.ko")
    settings=$bundle/bin/receive.json
    kernel_license=$bundle/KERNEL-MODULES-LICENSE.txt
    backend_license=$bundle/KODROP-BACKEND-LICENSE.txt
    owly_license=$bundle/OWLY-LICENSE.txt
fi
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
    local release=$1
    if [[ ! -s $release ]] || ! sh scripts/check-elf.sh "$release" >/dev/null; then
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
    mtp put "$source" "$remote" --replace --verify
}

download_pair() {
    local remote=$1 local_file=$2
    mtp get "$remote" "$local_file" &&
        mtp get "$remote.sha256" "$local_file.sha256"
}

verify_pair() {
    local file=$1 expected actual
    expected=$(cat "$file.sha256") &&
        [[ $expected =~ ^[0-9a-f]{64}$ ]] &&
        actual=$(digest "$file") &&
        [[ ${actual%% *} == "$expected" ]]
}

upload_pair() {
    local source=$1 remote=$2
    # Publish the checksum first so an interrupted activation fails closed.
    replace_remote "$source.sha256" "$remote.sha256" &&
        replace_remote "$source" "$remote"
}

activate_ui() {
    local source=$1 fallback=${2:-}
    if upload_pair "$source" "$active" &&
        download_pair "$active" "$scratch/activated" &&
        cmp "$source.sha256" "$scratch/activated.sha256" &&
        verify_pair "$scratch/activated"; then
        printf 'Verified active UI SHA-256 %s\n' "$(cat "$source.sha256")"
        return 0
    fi

    echo 'PaperDrop UI activation failed.' >&2
    if [[ -n $fallback ]] && upload_pair "$fallback" "$active"; then
        echo 'Restored and verified the fallback UI.' >&2
    else
        echo 'Reconnect USB and run scripts/deploy.sh rollback before launching PaperDrop.' >&2
    fi
    return 1
}

listed_names() {
    local folder=$1
    shift
    mtp ls --json "$folder" | python3 -c '
import json, sys
names = {item["filename"] for item in json.load(sys.stdin)["objects"]}
print("\n".join(name for name in sys.argv[1:] if name in names))
' "$@"
}

listed() {
    grep -Fxq -- "$2" <<< "$1"
}

sync_support_file() {
    local source=$1 remote=$2 names=$3 installed=$scratch/${2##*/}.installed
    if listed "$names" "${remote##*/}"; then
        mtp get "$remote" "$installed" || return
        if cmp -s "$source" "$installed"; then
            return 0
        fi
    fi
    replace_remote "$source" "$remote"
}

if [[ $1 == install || $1 == update || $1 == verify ]]; then
    release=$scratch/release
    if [[ -f $binary ]]; then
        cp "$binary" "$release"
    fi
    verify_payload "$release"
    binary_digest=$(digest "$release")
    printf '%s\n' "${binary_digest%% *}" > "$release.sha256"
    if [[ $bundle == extensions/paperdrop ]]; then
        cmp "$release.sha256" "$binary.sha256"
        cmp "$release" "$binary.app"
        cmp "$release.sha256" "$binary.app.sha256"
        for required in "$bundle/config.xml" "$bundle/menu.json" "$bundle/bin/run.sh" \
            "$bundle/bin/status.sh" "$kernel_license" "$backend_license" "$owly_license" "$settings"; do
            if [[ ! -s $required ]]; then
                echo "Missing release file: $required" >&2
                exit 1
            fi
        done
    fi
    if [[ $1 == verify ]]; then
        exit 0
    fi
fi

if [[ $1 == update || $1 == rollback ]]; then
    active=$extension/bin/paperdrop.app
    previous=$active.previous
    bin_names=$(listed_names "$extension/bin" paperdrop.app paperdrop.app.sha256 run.sh status.sh)
    active_state=missing
    if listed "$bin_names" paperdrop.app && listed "$bin_names" paperdrop.app.sha256; then
        download_pair "$active" "$scratch/current"
        active_state=invalid
        if verify_pair "$scratch/current"; then
            active_state=verified
        fi
    elif listed "$bin_names" paperdrop.app || listed "$bin_names" paperdrop.app.sha256; then
        active_state=invalid
    fi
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
    mtp mkdir "$extension"
    mtp mkdir "$extension/bin"
    mtp put "$release" "$extension/bin/paperdrop" --verify
    mtp put "$release.sha256" "$extension/bin/paperdrop.sha256" --verify
    mtp put "$release" "$extension/bin/paperdrop.app" --verify
    mtp put "$release.sha256" "$extension/bin/paperdrop.app.sha256" --verify
    mtp put "$bundle/bin/run.sh" "$extension/bin/run.sh" --verify
    mtp put "$bundle/bin/status.sh" "$extension/bin/status.sh" --verify
    for module in "${modules[@]}"; do
        mtp put "$module" "$extension/bin/${module##*/}" --verify
    done
    mtp put "$kernel_license" "$extension/KERNEL-MODULES-LICENSE.txt" --verify
    mtp put "$backend_license" "$extension/KODROP-BACKEND-LICENSE.txt" --verify
    mtp put "$owly_license" "$extension/OWLY-LICENSE.txt" --verify
    mtp put "$settings" "$extension/bin/receive.json" --verify
    mtp put "$bundle/config.xml" "$extension/config.xml" --verify
    mtp put "$bundle/menu.json" "$extension/menu.json" --verify
    echo 'Unplug USB, then select PaperDrop → Launch PaperDrop in KUAL.'
elif [[ $1 == update ]]; then
    menu_names=$(listed_names "$extension" menu.json)
    case $active_state in
        missing)
            # Bootstrap the UI slot from the verified diagnostic installation.
            download_pair "$extension/bin/paperdrop" "$scratch/current"
            if ! verify_pair "$scratch/current"; then
                echo 'The installed diagnostic binary failed checksum verification.' >&2
                exit 1
            fi
            ;;
        invalid)
            echo 'The active UI pair is incomplete or invalid. Run scripts/deploy.sh rollback first.' >&2
            exit 1
            ;;
    esac
    if [[ $active_state == verified && ${binary_digest%% *} == "$(cat "$scratch/current.sha256")" ]]; then
        printf 'Already active and verified at SHA-256 %s\n' "${binary_digest%% *}"
    else
        upload_pair "$scratch/current" "$previous"
        activate_ui "$release" "$scratch/current"
    fi
    sync_support_file "$bundle/bin/run.sh" "$extension/bin/run.sh" "$bin_names"
    sync_support_file "$bundle/bin/status.sh" "$extension/bin/status.sh" "$bin_names"
    sync_support_file "$bundle/menu.json" "$extension/menu.json" "$menu_names"
    echo 'PaperDrop UI and KUAL files verified.'
elif [[ $1 == rollback ]]; then
    download_pair "$previous" "$scratch/rollback"
    if ! verify_pair "$scratch/rollback"; then
        echo 'The previous UI binary does not match its checksum; rollback refused.' >&2
        exit 1
    fi
    fallback=
    if [[ $active_state == verified ]]; then
        if cmp -s "$scratch/current.sha256" "$scratch/rollback.sha256"; then
            echo 'The previous UI is already active and verified.'
            exit 0
        fi
        upload_pair "$scratch/current" "$active.rolled-back"
        fallback=$scratch/current
    fi
    activate_ui "$scratch/rollback" "$fallback"
    echo 'Previous UI restored and verified.'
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
