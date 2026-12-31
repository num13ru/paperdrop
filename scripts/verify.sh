#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

echo 'Checking formatting and host Rust code'
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings

linux_target=x86_64-unknown-linux-gnu
host=$(rustc -vV | sed -n 's/^host: //p')
if [[ $host != "$linux_target" ]]; then
    echo "Checking Linux code for $linux_target"
    cargo check --locked --workspace --all-targets --target "$linux_target"
fi

echo "Running workspace tests on $host"
cargo test --locked --workspace

echo 'Checking installer, release packaging and KUAL files'
shellcheck scripts/{verify,deploy,package-release}.sh kindle-extension/paperdrop/bin/{run,status}.sh
python3 -B scripts/test-deploy.py
python3 -m json.tool kindle-extension/paperdrop/menu.json >/dev/null

echo 'Building and verifying the ARMv7 ELF'
sh scripts/build.sh
