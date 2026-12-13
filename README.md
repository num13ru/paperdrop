# PaperDrop

PaperDrop is a native AirDrop receiver for the Kindle Paperwhite 12th generation (PW6), targeting firmware 5.17.1.0.4 with the stock wireless driver.

Milestone 2B established the bounded KODrop-derived receiver and verified TXT and EPUB transfers on the target. Milestone 3 adds a standalone E-Ink and touch application, real staged-byte progress, explicit Accept/Decline controls, sequential transfers, cancellation, graceful EXIT, and KUAL launch/update support. **The native UI is implementation-complete but hardware acceptance is still pending.** [Milestone 3 status](docs/milestones/milestone-3-native-application.md)

## Build and check

The pinned environment includes Rust, the ARMv7 musl target, LLVM, and the required cross-compiler settings. Use `nix develop path:.` in a checkout with untracked files.

```sh
nix develop path:. -c cargo fmt --all -- --check
nix develop path:. -c cargo clippy --workspace --all-targets -- -D warnings
nix develop path:. -c cargo test --workspace
nix develop path:. -c sh scripts/build.sh
```

The release is `target/armv7-unknown-linux-musleabihf/release/paperdrop`. The build script checks for a statically linked ARMv7 executable. Host and Linux tests need no Kindle Wi-Fi hardware and do not activate the native radio.

## Commands

| Command | Behavior |
| --- | --- |
| `paperdrop --version` | Print the application version |
| `paperdrop capabilities` | Report the pinned Owly revision and native operations |
| `paperdrop doctor` | Report target, driver, privilege, destination, recovery, and TLS checks |
| `paperdrop --config FILE receive` | Run the bounded diagnostic receiver with automatic file acceptance |
| `paperdrop --config FILE app` | Run the full-screen touch application with explicit acceptance |
| `paperdrop preview [DIRECTORY]` | Render all application states to PGM files without opening radio or Kindle devices |

The native application opens `/dev/fb0` and exclusively grabs the one direct Type-B touchscreen. The UI thread owns display and touch; a separate worker owns radio, receiver, and filesystem operations. EXIT stops the receiver before transport and native-radio cleanup. The existing `NativeSession` retains its independent watchdog and restores sleep and Wi-Fi state.

The bundled configuration enables a finite 120-second native receive window:

```json
{
  "receiver_name": "PaperDrop",
  "destination": "/mnt/us/documents",
  "max_transfer_bytes": 268435456,
  "native_radio_enabled": true,
  "receive_seconds": 120
}
```

Native radio remains disabled in the default configuration. Do not enable it outside an approved hardware test.

## Receiver behavior

Only new, flat document files with validated names are accepted. URLs, directories, traversal, excess sizes, and existing-name collisions are refused. The graphical application requires a matching touch Accept; concurrent requests are declined. The diagnostic `receive` command retains automatic acceptance for the established test workflow.

Progress counts uncompressed bytes only after they are successfully written to staging. Offered file sizes provide the expected total; missing sizes produce an indeterminate indicator. Transport/TLS bytes are never compared with uncompressed file totals. Completed files are published individually with no intentional overwrite, and the completion screen reports their actual names and byte count.

Application termination or power loss can leave a hidden `.paperdrop-*` staging directory. Review and remove stale staging only while PaperDrop is stopped. A `/mnt/us/paperdrop/recovery.required` marker blocks new native sessions until the device state has been reviewed. [Radio contract](docs/architecture/radio-contract.md)

## Kindle installation and updates

Use the existing `mtp-rs` workflow and a jailbroken PW6 with KUAL. Confirm the attached Kindle and select its USB `location` with a `0x` prefix.

```sh
mtp-rs devices --json
nix develop path:. -c bash scripts/deploy.sh install "$kindle_usb_location"
```

A new installation refuses an occupied extension path. For an existing installation, update only the UI slot while retaining the diagnostic binary and previous UI copy:

```sh
nix develop path:. -c bash scripts/deploy.sh update "$kindle_usb_location"
nix develop path:. -c bash scripts/deploy.sh rollback "$kindle_usb_location"
```

The update verifies the ARM executable, pinned local helper artifacts, and the installed checksum. It retains a rollback pair before replacing the UI and verifies the installed pair by reading it back. A matching UI and matching launcher files are skipped. If activation fails, the script attempts to restore the previous pair. Use `rollback` if an interruption leaves the active pair incomplete or invalid.

Unplug USB and select **PaperDrop → Launch PaperDrop** in KUAL. The existing **Check capabilities**, timed diagnostic receive, recovery, and status entries remain available. After EXIT, reconnect USB, confirm the current location, and fetch the latest report:

```sh
mtp-rs devices --json
nix develop path:. -c bash scripts/deploy.sh fetch "$kindle_usb_location"
```

Reports and exit statuses live under `/mnt/us/paperdrop/run.*`; `fetch` saves them under `artifacts/hardware/`. To uninstall, remove `/extensions/paperdrop` through `mtp-rs` only after confirming the USB location. Remove `/paperdrop` separately only if reports and recovery state should also be deleted.
