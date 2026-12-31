#!/usr/bin/env bash
# Build the PW6 installation ZIP and corresponding source from a clean checkout.
set -euo pipefail
export LC_ALL=C TZ=UTC
umask 022

if [[ $# != 3 || ! $1 =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo 'Usage: bash scripts/package-release.sh vX.Y.Z INPUTS NEW_OUTPUT' >&2
    exit 2
fi
tag=$1
inputs=$(realpath -e -- "$2")
output=$(realpath -m -- "$3")
if [[ -e $3 || -L $3 ]]; then
    echo "Output already exists: $3" >&2
    exit 1
fi
cd "$(dirname "${BASH_SOURCE[0]}")/.."
bundle=kindle-extension/paperdrop
version=$(yq -p toml -o yaml -e '.package.version' Cargo.toml)
kual=$(yq -p xml -o yaml -e '.extension.information.version' "$bundle/config.xml")
if [[ $tag != "v$version" || $version != "$kual" ]]; then
    echo "Tag $tag, Cargo $version and KUAL $kual must match." >&2
    exit 1
fi

prefix=paperdrop-$tag
config=pw6-5.17.1.0.4.config
mkdir -p -- "$(dirname "$output")"
work=$(mktemp -d "$(dirname "$output")/.paperdrop.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
assets=$work/assets
source_dir=$work/$prefix
payload=$work/install
extension=$payload/extensions/paperdrop
bin=$extension/bin
mkdir -p "$assets" "$source_dir" "$bin" "$payload/scripts"

cp "$inputs/$config" "$source_dir/"
digest=$(sha256sum < "$source_dir/$config")
if [[ ${digest%% *} != c58b82b58c8bdc9d49c6fa6a0f7fdc8ec3acb0e2e5dc4dd7fe251ced2be743aa ]]; then
    echo 'Unexpected PW6 kernel configuration digest.' >&2
    exit 1
fi

stage_payload() {
    cp LICENSE flake.nix assets/fonts/LICENSE-{IBM-Plex,Inter}.txt "$payload/"
    cp docs/installation.md "$payload/INSTALL.md"
    cp scripts/{deploy,check-elf}.sh "$payload/scripts/"
    cp "$bundle"/{menu.json,config.xml} "$extension/"
    cp licenses/kernel-modules-GPL-2.0.txt "$extension/KERNEL-MODULES-LICENSE.txt"
    cp licenses/kodrop-backend-MIT.txt "$extension/KODROP-BACKEND-LICENSE.txt"
    cp vendor/owly-airdrop/LICENSE "$extension/OWLY-LICENSE.txt"
    cp "$bundle"/bin/{run,status}.sh "$bundle/receive.json" "$inputs"/kodrop_{rx,tx}_probe.ko "$bin/"
    cp target/armv7-unknown-linux-musleabihf/release/paperdrop "$bin/"
    if [[ -n $(find "$payload" -type f -empty -print -quit) ]]; then
        echo 'Release payload contains an empty file.' >&2
        exit 1
    fi
    sha256sum < "$bin/paperdrop" | cut -d ' ' -f1 > "$bin/paperdrop.sha256"
    cp "$bin/paperdrop" "$bin/paperdrop.app"
    cp "$bin/paperdrop.sha256" "$bin/paperdrop.app.sha256"
    find "$payload" -type f -exec chmod 644 {} +
    chmod 755 "$payload"/scripts/*.sh "$bin"/*.sh "$bin"/paperdrop{,.app}
}

build_zip() (
    cd "$payload"
    # ZIP records local time with a 1980 epoch. Exclude host-specific extra fields.
    find . -type f -exec touch -t 198001010000 {} +
    archive=$assets/$prefix-pw6-fw5.17.1.0.4.zip
    find . -type f -print | sort | zip -q -X "$archive" -@
    unzip -q "$archive" -d "$work/check"
    diff -qr . "$work/check"
    cd "$work/check"
    settings=$(yq -p json -o json -I=0 'sort_keys(.)' extensions/paperdrop/bin/receive.json)
    if [[ $settings != '{"destination":"/mnt/us/documents","max_transfer_bytes":268435456,"native_radio_enabled":true,"receive_seconds":120,"receiver_name":"PaperDrop"}' ]]; then
        echo 'Unexpected receiver defaults.' >&2
        exit 1
    fi
    bash scripts/deploy.sh verify
)

build_source() {
    # Only tracked project files and the reviewed kernel configuration belong here.
    git ls-files -z -- .cargo Cargo.toml Cargo.lock flake.nix LICENSE README.md SECURITY.md \
        assets docs kindle-extension kindle-ui licenses native radio scripts src tests vendor |
        tar --null -T - -cf - | tar -C "$source_dir" -xf -
    for required in native/{rx,tx}-helper/Makefile native/rx-helper/kodrop_rx_probe.c \
        native/tx-helper/{kodrop_tx_probe.c,vendor_guards.h} scripts/build-{kernel-abi,native}.sh \
        docs/architecture/pw6-kernel-build-environment.md; do
        if [[ ! -s $source_dir/$required ]]; then
            echo "Missing helper build material: $required" >&2
            exit 1
        fi
    done
    tar -C "$work" --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner \
        --mode='u=rwX,go=rX' -cf - "$prefix" | gzip -n > "$assets/$prefix-source.tar.gz"
}

stage_payload
build_zip
build_source
cd "$assets"
cat > RELEASE-NOTES.md <<'NOTES'
For jailbroken Kindle Paperwhite 12th generation (PW6) only.
Requires firmware 5.17.1.0.4, KUAL and the stock Wi-Fi driver.

Verify SHA256SUMS before extracting the installation ZIP. Follow INSTALL.md.
The source tarball includes helper sources, build scripts and the kernel configuration.
NOTES
sha256sum RELEASE-NOTES.md "$prefix"-*.zip "$prefix"-*.tar.gz > SHA256SUMS
cd "$work"
mv -T --no-clobber "$assets" "$output"
test ! -d "$assets"
