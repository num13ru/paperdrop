# PaperDrop roadmap

| Milestone | Outcome | Status |
| --- | --- | --- |
| 0. Hardware discovery | Establish the initial PW6 baseline in `paperdrop-probe` | Prior reports available |
| 1. Integration foundation | Select upstream, extract the radio contract, build and run read-only diagnostics on PW6 | Integration foundation ready. Host, ARMv7 and physical KUAL checks passed |
| 2. AWDL radio transport | Verify the minimum stock radio paths or decide on an approved alternative | Radio blocked. Stock TX review and KoDrop ABI comparison completed. [Findings](docs/milestones/milestone-2-stock-radio.md) |
| 3. Bidirectional AWDL | Demonstrate discovery, synchronization and scoped IPv6 with an owned Apple device | Pending |
| 4. Native AirDrop MVP | Accept an AirDrop transfer, publish a file under `/mnt/us/documents`, verify SHA-256 and stop cleanly | Pending |
| 5. Kindle application experience | E-Ink interface, confirmation and progress | Pending |
| 6. Reliability and distribution | Packaging, firmware support, power and recovery | Pending |

[Milestone 1 results](docs/milestones/milestone-1-results.md) · [Radio research backlog](docs/architecture/driver-strategy.md)
