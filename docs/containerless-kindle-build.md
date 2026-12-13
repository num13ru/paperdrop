# Containerless Kindle build

## Build and verify

Run these commands from the PaperDrop checkout on Apple Silicon macOS, ARM64 Linux, or x86-64 Linux. The default development shell pins Rust, the ARMv7 musl target, and LLVM. Use `nix develop path:. -c` in place of `nix develop -c` when the checkout has untracked source files.

```sh
nix develop -c cargo fmt --all -- --check
nix develop -c cargo clippy --locked --workspace --all-targets -- -D warnings
nix develop -c cargo test --locked --workspace
nix develop -c shellcheck scripts/deploy.sh kindle-extension/paperdrop/bin/run.sh kindle-extension/paperdrop/bin/status.sh
nix develop -c python3 scripts/test-deploy.py
nix develop -c python3 -m json.tool kindle-extension/paperdrop/menu.json >/dev/null
nix develop -c sh scripts/build.sh
```

`scripts/build.sh` uses Cargo's `armv7-unknown-linux-musleabihf` target with LLVM and `rust-lld`. It produces `target/armv7-unknown-linux-musleabihf/release/paperdrop` and checks that the ELF is statically linked, little-endian ARMv7, and hard-float.

Run the workspace test and Clippy commands on a Linux host to exercise Linux-only code. The macOS host suite covers platform-independent code, and the ARM cross-build compiles the Kindle code. Device execution and wireless integration are separate checks. The deployment regression suite uses simulated MTP and runs without a Kindle.

## Deployment

Use the verified release with the [Kindle installation and update commands](../README.md#kindle-installation-and-updates). The deploy script needs `mtp-rs` on `PATH`, the pinned firmware-matched helper artifacts for install or update, and the USB location of the target PW6. The app build does not rebuild the helpers. Use the Linux `kernel-abi` Nix shell and the [kernel build guide](architecture/pw6-kernel-build-environment.md) for helper work.

## Build outputs and caches

| Location | Contents |
| --- | --- |
| `target/` | Cargo host and ARMv7 build outputs |
| `artifacts/hardware/` | Local helper artifacts and Kindle reports |
| Cargo registry under `CARGO_HOME` | Downloaded Cargo dependencies |
| `/nix/store` | Nix-managed toolchains and packages |

Use `nix develop -c cargo clean` when you need to clear Cargo outputs. Keep device reports and firmware-matched helper artifacts available for deployment and verification.
