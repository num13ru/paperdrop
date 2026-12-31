# PaperDrop

![Rust](https://img.shields.io/badge/Rust-000000?style=flat&logo=rust&logoColor=white)
[![CI](https://github.com/num13ru/paperdrop/actions/workflows/ci.yml/badge.svg?branch=master)](https://github.com/num13ru/paperdrop/actions/workflows/ci.yml)

PaperDrop is an AirDrop receiver for a jailbroken **Kindle Paperwhite (12th generation, PW6)** running **firmware 5.17.1.0.4**. Send files using only Apple’s built-in AirDrop picker. Launch PaperDrop from **KUAL**, independently of KOReader. It uses the stock Kindle Wi-Fi driver with two firmware-matched kernel helpers loaded for each session.

## Demo

<img src="docs/media/duplicate-resolution.png" width="260" alt="Offline PaperDrop preview showing an incoming file and buttons to decline, keep both copies, or replace the existing file">

Rendered offline from sample UI state. See the [transfer previews and recording checklist](docs/demo-recording.md).

## Features

- Review incoming offers on the Kindle and choose whether to accept.
- See progress based on bytes written to staging and the names of saved files.
- Resolve duplicate filenames with **Keep both** or, for eligible files, **Replace existing**.
- Set the receiver name and save directory. Recover supported interrupted radio sessions from KUAL.

## Requirements

- Jailbroken Kindle Paperwhite (12th generation, PW6) on **5.17.1.0.4**, with its stock Wi-Fi driver and working KUAL installation.
- A file manager that can access your Kindle over USB (MTP).
- A nearby compatible Apple sender using the system AirDrop picker.

## Install and update

Download the **PW6 installation ZIP** from [GitHub Releases](https://github.com/num13ru/paperdrop/releases). Follow the [USB installation guide](docs/installation.md#install-the-release-zip) or [update an existing installation](docs/installation.md#manual-updates).

If no ZIP is available yet, you can [build from source](docs/containerless-kindle-build.md).

## Usage

1. Launch PaperDrop from KUAL. When it’s ready, share a file via AirDrop on your Apple device and select **PaperDrop**.
2. Review the offer on the Kindle. After accepting, wait for the saved filename. Files go to `/mnt/us/documents` by default.
3. Tap **EXIT** and let PaperDrop return control to the Kindle before resuming normal Wi-Fi use.

## How it works

Owly handles AirDrop protocol messages and AWDL, Apple’s peer-to-peer wireless transport. A KoDrop-derived radio backend connects AWDL to the stock driver through firmware-matched helpers. PaperDrop owns the Kindle UI, acceptance, file validation, publication, and recovery. [Architecture](docs/architecture.md)

## Compatibility

Physical reports record AirDrop reception of TXT and EPUB files through the timed KUAL receiver on PW6 **5.17.1.0.4**. The standalone app has a recorded on-device display check and host-side transfer tests. Full interactive hardware acceptance, the successful sender’s exact model and OS version, and broader Apple sender coverage remain open. [Compatibility and evidence](docs/compatibility.md)

## Limitations

PaperDrop receives flat files, one transfer at a time, with a default 256 MiB uncompressed transfer limit. It temporarily disconnects the Kindle from its regular Wi-Fi network. Saving a file and indexing or opening it in the Kindle library are separate steps. [Transfer limits](docs/compatibility.md#transfer-limits) · [Network requirements](docs/compatibility.md#network-and-sender-requirements)

## Security

AirDrop traffic uses TLS. The sender name in the prompt is peer-provided and unauthenticated. Use **Launch PaperDrop** for manual approval. **Receive for 120 seconds** is a diagnostic mode that automatically accepts eligible offers and keeps both copies on collisions. [Security model](SECURITY.md)

## Development and diagnostics

- [Nix build, ARMv7 verification, MTP deployment, and configuration](docs/containerless-kindle-build.md)
- [KUAL diagnostics and interrupted-session recovery](docs/installation.md#recover-after-an-interruption)
- [Release candidate and remaining checks](docs/release-readiness.md) · [Roadmap](ROADMAP.md)
- [GitHub Actions and draft releases](docs/releasing.md)

## Credits

**Owly** supplies the AirDrop and AWDL protocol code. **KoDrop** supplies the basis for the radio backend and kernel helpers. PaperPad and PaperDrop Probe provide prior Kindle work. See the [project background and full credits](docs/project-background.md).

## License

PaperDrop’s original userspace code and docs are [MIT-licensed](LICENSE). The [kernel helpers](licenses/kernel-modules-GPL-2.0.txt) are GPL-2.0-only. The [KoDrop backend](licenses/kodrop-backend-MIT.txt) and [Owly](vendor/owly-airdrop/LICENSE) carry MIT notices. The [Inter and IBM Plex Mono fonts](assets/fonts/SOURCES.md) use the SIL Open Font License 1.1.
