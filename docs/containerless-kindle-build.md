# Build and deploy PaperDrop

This guide covers building from source, preparing the firmware-matched helpers, deployment, and diagnostics. See [installation and first transfer](installation.md) for the Kindle workflow and [release readiness](release-readiness.md) for the archive requirements.

## Build and verify

Run these commands from the PaperDrop checkout on Apple Silicon macOS, ARM64 Linux, or x86-64 Linux. The default development shell pins Rust, the ARMv7 musl target, and LLVM. Use `nix develop path:. -c` in place of `nix develop -c` when the checkout has untracked source files.

```sh
nix develop -c cargo fmt --all -- --check
nix develop -c cargo clippy --locked --workspace --all-targets -- -D warnings
nix develop -c cargo test --locked --workspace
nix develop -c shellcheck scripts/deploy.sh scripts/package-release.sh kindle-extension/paperdrop/bin/run.sh kindle-extension/paperdrop/bin/status.sh
nix develop -c python3 scripts/test-deploy.py
nix develop -c python3 -m json.tool kindle-extension/paperdrop/menu.json >/dev/null
nix develop -c sh scripts/build.sh
```

`scripts/build.sh` uses Cargo's `armv7-unknown-linux-musleabihf` target with LLVM and `rust-lld`. It produces `target/armv7-unknown-linux-musleabihf/release/paperdrop` and checks that the ELF is statically linked, little-endian ARMv7, and hard-float.

Run the workspace test and Clippy commands on a Linux host to exercise Linux-only code. The macOS host suite covers platform-independent code, and the ARM cross-build compiles the Kindle code. Device execution and wireless integration are separate checks. The deployment regression suite uses simulated MTP and runs without a Kindle.

## Prepare to deploy

Use a jailbroken Kindle Paperwhite (12th generation, PW6) on firmware **5.17.1.0.4** with KUAL and the stock Wi-Fi driver. Have `mtp-rs` on the host's `PATH`. [mtp-rs CLI](https://crates.io/crates/mtp-rs-cli)

Install and update require the verified ARMv7 release and the two firmware-matched helper artifacts. The deploy script checks the helpers against pinned SHA-256 digests. Build them in the Linux `kernel-abi` Nix shell using the firmware-matched inputs. [Kernel build guide](architecture/pw6-kernel-build-environment.md) · [Expected helper paths and digests](../scripts/deploy.sh)

Connect the Kindle by USB and confirm the target. Set `kindle_usb_location` to the Kindle's current USB location in decimal or `0x`-prefixed hexadecimal. `mtp-rs devices` lists attached devices.

## Install or update

Use `install` for a fresh `/extensions/paperdrop` directory.

```sh
nix develop -c bash scripts/deploy.sh install "$kindle_usb_location"
```

Use `update` for an existing installation. The script skips matching files, retains a verified rollback pair before replacing the UI, and reads back the active binary and checksum. The diagnostic binary stays in its own slot.

```sh
nix develop -c bash scripts/deploy.sh update "$kindle_usb_location"
```

After deployment, unplug the Kindle and select **PaperDrop → Launch PaperDrop** in KUAL.

## Configure the receiver

KUAL reads `/mnt/us/extensions/paperdrop/bin/receive.json` for both **Launch PaperDrop** and **Receive for 120 seconds**. The bundled configuration enables native radio on the target Kindle. The CLI defaults to disabled radio when started without a configuration file.

```json
{
  "receiver_name": "PaperDrop",
  "destination": "/mnt/us/documents",
  "max_transfer_bytes": 268435456,
  "native_radio_enabled": true,
  "receive_seconds": 120,
  "app_idle_seconds": 900
}
```

The interactive receiver allows 15 minutes of discovery and prompt time by default. It pauses that timeout during an accepted transfer and resumes the remaining idle time afterward. `receive_seconds` controls the diagnostic receiver's fixed window.

## Roll back, recover, or fetch a report

The updater attempts to restore the previous build if activation fails. If the active UI is incomplete or invalid after an interruption, reconnect USB and restore the verified rollback pair.

```sh
nix develop -c bash scripts/deploy.sh rollback "$kindle_usb_location"
```

After exiting PaperDrop, reconnect USB, confirm the current USB location, and fetch the latest device report from `/mnt/us/paperdrop/run.*`.

```sh
nix develop -c bash scripts/deploy.sh fetch "$kindle_usb_location"
```

The script saves `report.log` and `status.txt` under `artifacts/hardware/` and returns a failure status when the recorded run failed.

See the [installation guide](installation.md#recover-after-an-interruption) for radio recovery and uninstallation.

## CLI commands

| Command | Purpose |
| --- | --- |
| `paperdrop --version` | Print the application version |
| `paperdrop capabilities` | List radio operations and the pinned Owly revision |
| `paperdrop doctor` | Check target, driver, privileges, destination, recovery state, and TLS |
| `paperdrop --config FILE app` | Start the interactive receiver on the Kindle |
| `paperdrop --config FILE receive` | Run the timed diagnostic receiver, with automatic acceptance of eligible offers |
| `paperdrop preview [DIRECTORY]` | Render offline PGM UI previews on the host |

## Offline UI previews

Render the deterministic sample states from the checkout without opening Kindle hardware or starting the radio. Convert selected PGM images to PNG for the [public previews](demo-recording.md).

```sh
nix develop -c cargo run --locked --release -- preview artifacts/ui-preview
```

## Build outputs and caches

| Location | Contents |
| --- | --- |
| `target/` | Cargo host and ARMv7 build outputs |
| `artifacts/hardware/` | Local helper artifacts and Kindle reports |
| Cargo registry under `CARGO_HOME` | Downloaded Cargo dependencies |
| `/nix/store` | Nix-managed toolchains and packages |

Use `nix develop -c cargo clean` when you need to clear Cargo outputs. Keep device reports and firmware-matched helper artifacts available for deployment and verification.
