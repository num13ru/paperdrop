# Project background and upstreams

PaperDrop’s first milestone set out to receive AirDrop files directly on a Kindle using Apple’s normal sending workflow. The current project combines an embedded receiver, a bounded radio session, and a standalone Kindle application that lets the user approve incoming files and resolve filename collisions. [Original integration brief](<PaperDrop MVP — Milestone 1: AWDL & AirDrop Integration Foundation.md>) · [Current architecture](architecture.md)

## KoDrop

KoDrop supplied the driver-assisted starting point for the radio path. The port is based on revision [`adf07cb79b44ffb9405a08ed1c97a0d4debb46a6`](https://github.com/hmcneill46/kodrop.koplugin/tree/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6), whose documented PW6 target is firmware **5.18.1**.

- PaperDrop ports the GPL-2.0-only RX and TX helper sources and adapts their driver offsets, instruction guards, kernel ABI, and bounded frame leases to **5.17.1.0.4**. KoDrop’s published helper binaries target its own firmware.
- The KoDrop-derived Rust backend retains its bounded radio frame interfaces, monitor data reception, direct-MSDU transmission, and integration with Owly. PaperDrop adds its own session readiness and stop handling.
- PaperDrop implements channel, TUN, and radio lifecycle control in Rust, with independent watchdog recovery. KUAL launches its native display and touchscreen UI. The runtime has no Lua or KOReader dependency. The app supplies interactive acceptance, staged progress, and explicit collision policies.

The backend’s upstream manifest declares MIT. The reviewed KoDrop checkout did not include a separate license for its Lua runtime scripts, and PaperDrop reimplemented that behavior. [Source provenance](../native/UPSTREAM.md) · [Backend notice](../licenses/kodrop-backend-MIT.txt) · [Helper license](../licenses/kernel-modules-GPL-2.0.txt)

## Owly

PaperDrop uses Owly’s AWDL driver loop and AirDrop protocol, mDNS, TLS identity, and archive code. Both upstream components use revision [`b611c3024924cf9fa20a048dfeaaafd3ce1e39c2`](https://github.com/t4t5/owly/tree/b611c3024924cf9fa20a048dfeaaafd3ce1e39c2). The workspace gets `owly-awdl` directly from that Git revision and vendors `owly-airdrop` with a standalone manifest. The source patch uses `rustix` for `RENAME_NOREPLACE` in place of a glibc-only wrapper, so the crate can build for ARMv7 Linux musl while retaining the no-replace kernel operation. [Manifest](../Cargo.toml) · [Vendoring record](../vendor/owly-airdrop/UPSTREAM.md) · [Owly MIT license](../vendor/owly-airdrop/LICENSE)

## Engineering history

| Stage | What it established |
| --- | --- |
| PaperDrop Probe and Milestone 1 | Recorded the target driver and PW6 baseline. An ARMv7 PaperDrop build ran read-only diagnostics via KUAL. [Probe research](https://github.com/num13ru/paperdrop-probe) · [Milestone 1 results](milestones/milestone-1-results.md) |
| Stock radio investigation | The reviewed stock userspace interfaces did not provide the raw AWDL Data TX path. This led to the firmware-matched KoDrop port. Findings about discovery in the earlier stock-only path are historical. [Stock radio findings](milestones/milestone-2-stock-radio.md) |
| Driver-assisted reception | Matched the kernel ABI, rebuilt the helpers, and exercised TXT and EPUB AirDrop reception and normal cleanup through timed KUAL diagnostics. [Build environment](architecture/pw6-kernel-build-environment.md) · [Milestone 2B results](milestones/milestone-2b-results.md) |
| PaperPad and the standalone app | PaperPad’s PW6 display research informed the backgroundless X11 cover and E Ink integration. PaperDrop has its own UI, input, receiver, and application lifecycle. The on-device display fix and remaining interactive tests are recorded separately. [PaperPad](https://github.com/num13ru/paperpad) · [Milestone 3 status](milestones/milestone-3-native-application.md) |

## Other credits

- OWL and OpenDrop are reference implementations of AWDL and AirDrop. [OWL](https://github.com/seemoo-lab/owl) · [OpenDrop](https://github.com/seemoo-lab/opendrop)
- KUAL launches the application. The deployment scripts use the `mtp-rs` CLI over USB. [KUAL](https://wiki.mobileread.com/wiki/Kindle_Unified_Application_Launcher) · [mtp-rs CLI](https://crates.io/crates/mtp-rs-cli)
- The UI bundles Inter and IBM Plex Mono with their SIL Open Font License notices. [Font sources and notices](../assets/fonts/SOURCES.md)
