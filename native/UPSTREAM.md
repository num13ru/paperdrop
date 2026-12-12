# Native source provenance

The native port is based on KODrop revision [`adf07cb79b44ffb9405a08ed1c97a0d4debb46a6`](https://github.com/hmcneill46/kodrop.koplugin/tree/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6), whose documented target is PW6 firmware 5.18.1. PaperDrop targets firmware 5.17.1.0.4 and does not reuse KODrop's published helper binaries.

| PaperDrop path | Upstream basis | Local changes |
| --- | --- | --- |
| `native/rx-helper/` | `native/rx_probe/` | Target-specific driver offsets, instruction guards, queue/descriptor integration, bounded peer Action export and lease checks for the 5.17.1.0.4 driver. |
| `native/tx-helper/` | `native/tx_probe/` | Target-specific direct-MSDU interfaces and guards, bounded frame admission and lease checks for the 5.17.1.0.4 driver. |
| `radio/src/{lib,bounded_air,lab_wire,linux_lab}.rs` | `backend/src/` | Retains the KRX1/KTX1 contracts, Radiotap Data RX, bounded direct-MSDU TX, TUN attachment and Owly driver integration; adds explicit readiness/stop channels and PaperDrop naming. |
| `radio/src/{channel,session,tun}.rs` | KODrop runtime behavior | Native Rust implementations for nl80211 remain-on-channel, temporary TUN ownership, timed sessions and independent recovery. No Lua runtime source is copied. |

KODrop's backend manifest declares MIT. The reviewed checkout has no standalone KODrop LICENSE file; `licenses/kodrop-backend-MIT.txt` preserves the declaration and the MIT text. The runtime scripts have no separate license grant in that checkout, so their behavior was reimplemented rather than copying Lua source. This notice does not claim a license grant for those scripts.

Both helper C files carry `GPL-2.0-only`; their license text is in `licenses/kernel-modules-GPL-2.0.txt`. The corresponding source and build instructions remain in this repository.

KODrop vendors Owly `9a676e11d011c34ea32798a2541f2b1eeb66e731`. PaperDrop retains its existing Owly revision `b611c3024924cf9fa20a048dfeaaafd3ce1e39c2`; the imported backend compiles against that revision without changing the pin. Owly's license and the local AirDrop source provenance are recorded under `vendor/owly-airdrop/`.

The target profile, artifact hashes and remaining runtime limits are in `pw6-5.17.1.0.4/profile.md`.
