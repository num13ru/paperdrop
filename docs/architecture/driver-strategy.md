# PW6 driver strategy

This is the historical radio research backlog. The [driver-assisted port](../milestones/milestone-2b-results.md) later demonstrated AirDrop reception on the target. See the [current architecture](../architecture.md) for the implemented radio path.

## Stock userspace

Keep the verified vendor monitor lifecycle and generic Data RX as the stock baseline. The first decision is whether the installed driver exposes usable raw AWDL Data TX. The stock monitor has no transmit callback, and ordinary managed TX only demonstrates Ethernet traffic. Required AWDL Action RX is also blocked at the monitor's host-side frame-type gate. An alternate management interface needs independent evidence before implementation. Stop stock-path integration if either operation has no usable stock route on the pinned module. [Installed module evidence](https://github.com/num13ru/paperdrop-probe/blob/fc722578ca8f7f6274211a1ba16ff8c87c69cf1a/docs/research/pw6-installed-wireless-driver.md) · [Coverage evidence](https://github.com/num13ru/paperdrop-probe/blob/fc722578ca8f7f6274211a1ba16ff8c87c69cf1a/docs/research/pw6-rx-coverage.md)

## Driver-assisted integration

KoDrop reports native reception on a PW6 with firmware 5.18.1, using firmware-matched kernel helpers for management RX and raw TX, userspace Radiotap Data RX, and L3 TUN. It also documents an FSP user-storage view that rejects the kernel's no-replace rename flag. The report narrows the areas to investigate. The matching kernel release string does not establish a matching module ABI or compatible filesystem behavior. For a future approved assessment on 5.17.1.0.4, compare the kernel config, exact module and firmware identifiers, symbol availability and CRCs, build prerequisites, cleanup behavior and source licensing. A different driver build may require different interfaces even when the device model is identical. [KoDrop validation and prerequisites](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/docs/BACKEND.md)

## Driver replacement

The exact Amazon kernel release contains platform integration sources, with the installed Gen4m implementation absent. Related Gen4m source helps interpret the binary. Its source compatibility, target kernel ABI, exact chipset and firmware agreement, and measured RF behavior are independent gates. The public katadelos search yielded no reviewable PW5 implementation. A replacement path carries greater integration and recovery work. Milestone 1 builds and installs neither drivers nor helpers. [Exact-release source review](https://github.com/num13ru/paperdrop-probe/blob/fc722578ca8f7f6274211a1ba16ff8c87c69cf1a/docs/research/pw6-vendor-source.md) · [Prior-art search](upstream-selection.md)

## Research backlog

PaperDrop Probe owns any approved measurements. PaperDrop integrates only operations that meet the acceptance evidence. Use an owned peer, a known legal channel and an independent recovery route for active radio work. Preserve and compare managed state at the end of each run.

| Priority | Task and Owly dependency | Smallest follow-up and acceptance | Risk and recovery |
| --- | --- | --- | --- |
| 1 | RADIO-001, `Air::send` for raw AWDL Data TX. No stock path verified. | Review reachable stock interfaces offline. If a credible route exists and an experiment is approved, require independently observed expected frame bytes and reception by an owned peer. | Bound RF work. Stop on errors and verify managed restoration. |
| 1 | RADIO-002, `Air::recv` for requested AWDL Action RX. Vendor monitor route filters it. | Check whether the installed management interface admits owned peer MIF/PSF. Accept only frames matching an independent observer with usable ordering and bounded receive latency. | Limit monitoring to the owned fixture. Close subscriptions and retain evidence of any filtering. |
| 2 | RADIO-003, `Air::send` for Action TX. Handler exists. | If existing evidence leaves a viable path, require independently captured expected action frames and peer recognition. | Carry the selected rate and ACK intent through the authorized test. Restore configuration. |
| 2 | RADIO-004, `Air::recv` for AWDL Data RX. Only generic/protected RX exercised. | Require at least one independently observed, well-formed AWDL data frame from an owned peer with matching payload delivered to Owly. | Use the verified lifecycle. Close capture and confirm it is gone. |
| 2 | RADIO-005, `Config.radio` fixed channel. One active capture reported channel 6. | Verify that a requested legal channel is established, remains stable for the bounded run and restores the baseline afterward. | Use only the selected legal channel and avoid automatic channel changes. |
| 3 | RADIO-006, `Air::recv` and driver `Instant`. TSFT is observed. | Characterize host receive latency around availability windows first. Only qualify TSFT and host-clock correlation if needed to meet the timing budget. | Bounding capture time and monitoring timestamps avoids an unnecessary clock-control experiment. |
| 3 | RADIO-007, `Netif` and scoped multicast. TUN access verified. | On an approved target session, validate a temporary L3 TUN or TAP with a scoped IPv6 address, multicast and both directions of packet delivery. Also qualify no-replace rename on the exact documents filesystem before production storage integration. | Own only temporary resources. Remove created interfaces and safely clean up test files. |
| 4 | RADIO-008, scoped `Mdns` and AirDrop discovery. Apple discovery is unresolved. | After the link works, confirm that an owned Mac and iPhone independently list the receiver through their native AirDrop pickers. Record sender mode/version, scope and withdrawal plus IP traffic evidence. | Keep an explicit receive window. Stop the listener and advertisement before restoring Wi-Fi. |

The physical radio status remains **RADIO_BLOCKED**. The Milestone 2 offline review ruled out standard management TX for raw Data and identified a kernel symbol-version mismatch in both published KoDrop helpers. [Milestone 2 stock-radio findings](../milestones/milestone-2-stock-radio.md) · [Radio contract](radio-contract.md)
