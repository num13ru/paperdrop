# PaperDrop

PaperDrop is building a native AirDrop receiver for the Kindle Paperwhite 12th generation. Milestone 1 provides a read-only application verified on PW6 firmware 5.17.1.0.4, a pinned Owly protocol integration, and storage tested on the development host. Native reception on this target is **radio blocked**. `receive` exits with an explicit error before radio or listener startup. [Milestone results](docs/milestones/milestone-1-results.md)

The driver-assisted port is blocked at the exact-target kernel build. The recovered configuration enables a component whose Kconfig is absent from Amazon’s source archive, and the published KODrop modules target a different kernel ABI. [Milestone 2B results](docs/milestones/milestone-2b-results.md)

## Build and check

The pinned environment includes Rust, the ARMv7 musl target and LLVM. Use `nix develop path:.` in a checkout with untracked files.

```sh
nix develop -c cargo fmt --all -- --check
nix develop -c cargo clippy --locked --all-targets -- -D warnings
nix develop -c cargo test --locked
nix develop -c sh scripts/build.sh
```

The release is `target/armv7-unknown-linux-musleabihf/release/paperdrop`. The build script prints its ELF headers and dynamic dependency information. Host testing needs no Wi-Fi hardware.

## Commands

| Command | Output |
| --- | --- |
| `paperdrop --version` | Application version |
| `paperdrop capabilities` | Owly revision, architecture, historical PW6 evidence and operations unavailable in this build |
| `paperdrop doctor` | JSON report of firmware, device, kernel, driver fingerprint, privilege, kernel interfaces, destination, recovery markers and TLS configuration |
| `paperdrop receive` | JSON Lines state and the reason reception is blocked, followed by exit status 1 |

`doctor` exits successfully when it produces a report. Inspect the individual results for missing or incompatible facilities. Kernel interface checks use read-only filesystem evidence. The TLS check builds an ephemeral server configuration in memory.

Pass `--config FILE` before a command to read a local JSON configuration. Default values are shown below.

```json
{
  "receiver_name": "PaperDrop",
  "destination": "/mnt/us/documents",
  "max_transfer_bytes": 268435456
}
```

Offline receiver tests exercise explicit acceptance, validation of flat regular-file uploads and cleanup. Publication begins when Owly validates the archive through its CPIO trailer and reports completion. Publication is atomic per file and requires same-filesystem no-replace rename support. Existing names are reported as collisions. A filesystem that rejects the atomic operation produces an error. Application termination by the OS or power loss can leave a hidden `.paperdrop-*` staging directory. Review and remove stale staging only while PaperDrop is stopped. [Radio contract](docs/architecture/radio-contract.md) · [Verification](docs/milestones/milestone-1-results.md)

## Kindle diagnostics through KUAL

Use the existing `mtp-rs` installation and a jailbroken PW6 with KUAL. Confirm which attached device is the Kindle and select its USB `location` with a `0x` prefix.

```sh
mtp-rs devices --json
nix develop -c bash scripts/deploy.sh install "$kindle_usb_location"
```

The installer refuses an occupied PaperDrop extension path, verifies each upload, and publishes the menu after the other files. Unplug USB and select **PaperDrop → Check capabilities** in KUAL. **Show status** displays the last check status. Reconnect USB, confirm the current USB location and fetch the result.

```sh
mtp-rs devices --json
nix develop -c bash scripts/deploy.sh fetch "$kindle_usb_location"
```

The launcher verifies the binary SHA-256 before execution. Reports and exit status files live under `/mnt/us/paperdrop/run.*`. Fetch saves the report under `artifacts/hardware/` even if Kindle execution failed. To uninstall, run `mtp-rs rm --yes --location "$kindle_usb_location" /extensions/paperdrop` after confirming the USB location. Remove `/paperdrop` separately if you want to delete its reports. Use the same extension path to clean up an interrupted install before retrying. [Build details](docs/architecture/armv7-compatibility.md)
