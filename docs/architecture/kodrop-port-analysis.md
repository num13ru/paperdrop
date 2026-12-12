# KODrop port analysis

PaperDrop targets PW6 firmware **5.17.1.0.4**. KODrop’s verified runtime targets **5.18.1** on the same Kindle model. The reviewed KODrop revision is `adf07cb79b44ffb9405a08ed1c97a0d4debb46a6`. It vendors Owly `9a676e11d011c34ea32798a2541f2b1eeb66e731`. PaperDrop retains Owly `b611c3024924cf9fa20a048dfeaaafd3ce1e39c2`. [KODrop backend and device evidence](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/docs/BACKEND.md) · [PaperDrop upstream selection](upstream-selection.md)

```mermaid
flowchart TD
  S[Exclusive receive session] --> W[Independent recovery watchers]
  S --> M[Wi-Fi snapshot, vendor monitor and channel]
  S --> H[Firmware-matched RX and TX helpers]
  M --> D[Data RX on Radiotap netdev]
  H --> A[Owly Air]
  D --> A
  A --> N[Owly AWDL node]
  N --> T[Owly Netif and temporary TUN]
  T --> R[Scoped mDNS and TLS receiver]
  R --> F[Accepted files and staged publication]
```

| Component | Source examined | Port decision |
| --- | --- | --- |
| Action RX helper | `native/rx_probe/kodrop_rx_probe.c` | Adapt the GPL-2.0-only observer after validating driver ownership, queue synchronization, descriptor layout and cleanup against the exact target. Preserve bounded inspection, peer-only export and single consumer. |
| Action and Data TX helper | `native/tx_probe/kodrop_tx_probe.c`, `vendor_guards.h` | Adapt the bounded direct-MSDU helper if the relevant driver interfaces and object ownership match. Preserve disabled-by-default operation, frame eligibility checks, attempt budgets, rate limits and expiry. |
| Helper userspace interfaces | `backend/src/{lab_wire,linux_lab}.rs`, `runtime/session-lease.lua` | Reuse the `KRX1`/`KTX1` record contract with local parsing and cancellation tests. Preserve kernel lease enforcement. First PoC uses a finite session. `KRL1` renewals belong to a later explicitly supported continuous mode. |
| Data RX and vendor monitor | `DataRx` and Radiotap parser, `runtime/service.sh` | The earlier target probe verified vendor monitor lifecycle and generic Data RX. Adapt KODrop’s framing and FCS checks to the saved target evidence. AWDL payload delivery stays unverified. |
| Channel lifecycle | `runtime/hold-channel.lua` and `runtime/service.sh` | KODrop waits for a remain-on-channel grant before starting the node. Retain the readiness/expiry/cancellation behavior and check channel 44 regulatory availability and driver grant behavior on the target. |
| `Air` and timing | `LabAir`, bounded TX worker and `driver::spawn` | Retain PaperDrop’s pinned Owly. Use the same `Air` contract with cancellation-safe receive and bounded backpressure. Owly’s driver uses host monotonic timing. Reference Data RX optionally carries RSSI. Neither fact establishes target TSFT accuracy. |
| TUN and `Netif` | `runtime/tun-session.lua` and `Tun` in `linux_lab.rs` | Adapt the L3 packet mapping and stable session MAC/link-local address pairing. Socket and mDNS scope use the TUN ifindex. Validate IPv6 multicast and owned interface cleanup on this build. |
| Receiver lifecycle and storage | `backend/src/bin/receive.rs`, `backend/vendor/owly-airdrop/KODROP-PATCHES.md` | Keep PaperDrop’s Owly TLS, acceptance, and storage adapter. Both projects address musl `renameat2` portability. KODrop documents an exclusive-copy fallback for its FSP view. PaperDrop currently fails closed if atomic no-replace publication is unavailable, and the 5.17.1.0.4 destination behavior remains untested. |
| Session state and recovery | `runtime/service.sh`, `runtime/watch.sh`, controller | Port the bounded lifecycle after verifying device properties, the Wi-Fi manager identity and private session storage. Reference cleanup tracks PID and start time, stops owned work, removes resources and restores Wi-Fi and power. Use independent recovery before radio takeover and acknowledge that userspace may lose control after a kernel or firmware hang. |
| Firmware and payload guards | `runtime/service.sh` and both `.c` files | Retain a target-specific driver identity, kernel fingerprint, module artifact hashes, and validated private layout. A release string and shared symbol CRCs alone do not qualify a target profile. |
| KOReader UI and Lua process glue | Controller and plugin frontend | Keep PaperDrop’s KUAL/CLI. Reuse lifecycle behavior after checking its target assumptions. |

[Pinned native sources](https://github.com/hmcneill46/kodrop.koplugin/tree/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/native) · [Pinned Rust backend](https://github.com/hmcneill46/kodrop.koplugin/tree/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/backend) · [Pinned runtime](https://github.com/hmcneill46/kodrop.koplugin/tree/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/runtime)

The implementation keeps the two native modules firmware-specific and brings the minimum channel, framing, TUN, and recovery behavior into PaperDrop. The backend manifest declares MIT and the Owly snapshots carry their MIT notices. Both adapted helper C files carry `GPL-2.0-only`. KODrop-derived native/backend source is now included with its notices; runtime Lua behavior was reimplemented because the reviewed checkout has no separate runtime license grant. [Native provenance](../../native/UPSTREAM.md) · [Helper ABI evidence](pw6-helper-abi-compatibility.md)
