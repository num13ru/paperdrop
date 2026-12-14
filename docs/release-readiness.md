# Release readiness

The local candidate is a static ARMv7 hard-float ELF for PW6 firmware **5.17.1.0.4**. The project’s locked Nix build and ELF check passed on macOS. Both local firmware-matched helpers matched the digests required by the deployment script. Earlier device runs establish timed AirDrop reception and a separate X11 display check. The current candidate still needs a fresh install and interactive acceptance run on the target. [Hardware reception](milestones/milestone-2b-results.md) · [Interactive status](milestones/milestone-3-native-application.md)

## Local candidate

| File | SHA-256 from the 14 December 2026 check |
| --- | --- |
| `target/armv7-unknown-linux-musleabihf/release/paperdrop` | `b44066214544b0745284be90396b8a6de6d845f9e4e458f3b207e80cacc39003` |
| `kodrop_rx_probe.ko` | `ab4ce79ee6d5a000dbe4098a6064eeb6a66f594cc6aac2caf6121373856cbc5c` |
| `kodrop_tx_probe.ko` | `1004b520cef8884503bf855f832724821df06cb40b02ca9fe65ea7f11fa193c3` |

These are checksums of the locally inspected files. The helper build guide and deploy script identify their provenance and expected locations. [Helper build instructions](architecture/pw6-kernel-build-environment.md) · [Deploy script](../scripts/deploy.sh)

## Payload layout

The existing MTP installer writes `/extensions/paperdrop/` directly. It installs `config.xml`, `menu.json`, and the kernel helper, KoDrop, and Owly license notices in the extension root, with the following files under `bin/`.

| Files | Role |
| --- | --- |
| `paperdrop`, `paperdrop.sha256` | Checked diagnostic binary and digest |
| `paperdrop.app`, `paperdrop.app.sha256` | Checked UI binary and digest. A fresh install uses the same ELF in both slots. |
| `run.sh`, `status.sh` | KUAL launcher and report display scripts, invoked with `sh`. The launcher verifies the binary and sets its executable bit if needed. |
| `receive.json` | Default receiver name `PaperDrop`, destination `/mnt/us/documents`, native radio enabled, 256 MiB transfer limit, 120-second diagnostic window |
| `kodrop_rx_probe.ko`, `kodrop_tx_probe.ko` | Helpers checked against pinned digests before deployment and again before native radio startup |

The layout comes from the script’s installer allowlist and KUAL metadata. Reports, captures, TLS keys, raw firmware dumps, and test fixtures belong outside a distributable payload. The project MIT and bundled font notices are available in the checkout for inclusion in an archive. [KUAL metadata](../kindle-extension/paperdrop/config.xml) · [Bundle defaults](../kindle-extension/paperdrop/receive.json) · [Licenses](../README.md#license)

A filesystem-backed MTP simulation using the actual local candidate verified all 14 installed files, both binary checksums, KUAL metadata, and the bundled configuration. A second install was refused and left the simulated device files byte-for-byte unchanged.

## Distributable release archive follow-up

The repository currently has no archive builder or standalone release asset. Use the existing [source checkout installation](installation.md) for developer evaluation.

- Produce a versioned archive for this exact Kindle and firmware from an allowlist of the verified payload. Include installation and recovery instructions, a checksum manifest, MIT and font notices, the kernel helper GPL-2.0-only notice, and corresponding helper source and build materials as required for binary distribution.
- Inspect the resulting archive in a clean directory and verify paths, SHA-256, modes, defaults, and both module identities. Check that the installer can use the unpacked files and the archive excludes local reports, private keys, credentials, device identifiers, and build-only inputs.
- On the target Kindle, verify a fresh MTP install and launch from KUAL. Run real AirDrop discovery, Decline, Accept, progress, two sequential verified files, both duplicate policies, sender withdrawal, and cancellation. Check that EXIT restores the display, touchscreen, normal Wi-Fi, and power state. Exercise supported interrupted-session recovery and installation rollback during an approved hardware run.
- Record the sender model, OS version, Wi-Fi association, Bluetooth, and AirDrop settings. Capture a real clip using the [demo checklist](demo-recording.md) when a device run is available.

## Security review notes

- The deployment checksum is a file-integrity check. Both the binary and its digest reside on writable storage. Install from a trusted source and distribute the candidate’s digest through a trusted channel.
- Replacement rechecks the approved destination entry immediately before an ordinary rename. A concurrent writer could change that entry between the check and the rename. Keep other writers out of the destination during transfer. [Replacement implementation](../src/storage.rs)
