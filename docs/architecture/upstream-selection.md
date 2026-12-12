# Upstream selection

PaperDrop selects **Owly 0.5.0** at revision **`b611c3024924cf9fa20a048dfeaaafd3ce1e39c2`**. The revision is a Cargo Git dependency for `owly-awdl`. The AirDrop library uses the same pinned source with a local Linux-musl build patch. The dependency lockfile records the complete Cargo graph. [Owly source](https://github.com/t4t5/owly/tree/b611c3024924cf9fa20a048dfeaaafd3ce1e39c2) · [Local patch provenance](../../vendor/owly-airdrop/UPSTREAM.md)

| Workspace member | Role and selection |
| --- | --- |
| `owly-awdl` | Selected with `driver`. The portable state machine handles TLVs, peers, election, sync and packet conversion. `driver::spawn` joins `Air` and `Netif` with Tokio, host time, peer reporting and cancellation. |
| `owly-airdrop` | Selected with default Tokio support plus `mdns`. Reuses `proto::receiver::Connection` events, archive rules and TLS identity/configuration. Scoped mDNS is available for future link bring-up. |
| `owly-radio` | Linux reference implementation. `Backend` manages link leases and recovery. The injection backend integrates nl80211, packet sockets, Radiotap, TAP, and a journal. Some profiles depend on hostapd or an existing managed connection. Its standard monitor setup has a recorded PW6 rejection. |
| `owlyd`, `owly-cli` | The daemon exposes radio leases via D-Bus. The CLI binds the link-scoped AirDrop receiver and advertises mDNS. The transmit CLI can wake receivers through BlueZ. These are references for orchestration. |
| `omdrop-owl`, `xtask` | OpenDrop-facing helper and development tooling, respectively. Neither is needed by Kindle diagnostics or the selected receiver components. |

Owly uses a configured fixed or shared channel and per-frame rate and ACK intent. Its portable driver consumes 802.11 frames without Radiotap or FCS and uses host monotonic timing. Link readiness also requires scoped IPv6 and multicast. The AirDrop crate's Tokio driver uses rustls and rcgen with an application-supplied crypto provider. PaperDrop uses the same ring provider as Owly’s CLI. The selected libraries have no runtime D-Bus, BlueZ, Avahi, NetworkManager, or hostapd dependency. macOS can run portable protocol tests. The Linux radio implementation expects Linux kernel interfaces. [AWDL driver](https://github.com/t4t5/owly/blob/b611c3024924cf9fa20a048dfeaaafd3ce1e39c2/crates/owly-awdl/src/driver.rs) · [AirDrop manifest](https://github.com/t4t5/owly/blob/b611c3024924cf9fa20a048dfeaaafd3ce1e39c2/crates/owly-airdrop/Cargo.toml) · [Radio code](https://github.com/t4t5/owly/tree/b611c3024924cf9fa20a048dfeaaafd3ce1e39c2/crates/owly-radio)

PaperDrop keeps the receiver at the `Connection` event boundary because it must enforce its own flat-file and publication policy. The upstream `driver::receiver::Receiver` binds a scoped socket and provides connection handling, but fixes its staging backend internally. The milestone exercises TLS and the connection adapter offline. A production listener and advertising lifecycle require a working AWDL link.

## Alternatives and prior art

| Source | Decision |
| --- | --- |
| [OWL](https://github.com/seemoo-lab/owl) and [OpenDrop](https://github.com/seemoo-lab/opendrop) | Useful reference implementations. Using the separate C AWDL and Python receiver projects would add two runtimes/build graphs and retain the same radio gap. |
| [opendrop-rs](https://github.com/ayourtch-llm/opendrop-rs) and [Samara](https://github.com/TurcanS/samara) | Deferred alternatives. The selected Owly revision already provides the AWDL transport seam and an AirDrop receiver with tests for both. |
| [katadelos public repositories](https://github.com/katadelos?tab=repositories) | The public repository listing and GitHub issue search did not surface a source tree, driver patch, or technical write-up attributable to the reported PW5 AirDrop implementation. Its availability and technical details remain unverified. |
| [KoDrop PW6 prototype](https://github.com/hmcneill46/kodrop.koplugin/tree/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6) | Public project reports native Mac and iPhone reception on firmware **5.18.1** using Owly with firmware-matched kernel helpers. Its report supports the feasibility of driver assistance on that build. PaperDrop targets **5.17.1.0.4** and retains the stock-userspace scope. |

Owly is MIT-licensed. Its copyright and license accompany the snapshot, and the MTP package carries the notice. PaperDrop now includes adapted KODrop GPL-2.0-only helpers and MIT-declared backend code; the exact provenance and runtime-license limitation are recorded separately. No PaperDrop Probe, Amazon or MediaTek source or binaries are included. [Probe evidence](https://github.com/num13ru/paperdrop-probe/tree/fc722578ca8f7f6274211a1ba16ff8c87c69cf1a/docs/research) · [Owly license](../../vendor/owly-airdrop/LICENSE) · [KODrop provenance](../../native/UPSTREAM.md)
