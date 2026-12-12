# PaperDrop roadmap

| Milestone | Outcome | Status |
| --- | --- | --- |
| 0. Hardware discovery | Establish the initial PW6 baseline in `paperdrop-probe` | Prior reports available |
| 1. Integration foundation | Select upstream, extract the radio contract, build and run read-only diagnostics on PW6 | Integration foundation ready. Host, ARMv7 and physical KUAL checks passed |
| 2A. Stock AWDL radio transport | Evaluate the built-in userspace radio interfaces | Radio blocked. [Stock-radio findings](docs/milestones/milestone-2-stock-radio.md) |
| 2B. Driver-assisted AWDL radio transport | Port the bounded KODrop backend to PW6 firmware 5.17.1.0.4 | Blocked by missing kernel source and ABI evidence. [Port findings](docs/milestones/milestone-2b-results.md) |
| 3. Bidirectional AWDL | Demonstrate discovery, synchronization and scoped IPv6 with an owned Apple device | Pending |
| 4. Native AirDrop MVP | Accept an AirDrop transfer, publish a file under `/mnt/us/documents`, verify SHA-256 and stop cleanly | Pending |
| 5. Kindle application experience | E-Ink interface, confirmation and progress | Pending |
| 6. Reliability and distribution | Packaging, firmware support, power and recovery | Pending |

[Milestone 1 results](docs/milestones/milestone-1-results.md) · [Radio research backlog](docs/architecture/driver-strategy.md)
