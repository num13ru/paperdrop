# PaperDrop roadmap

| Milestone | Outcome | Status |
| --- | --- | --- |
| 0. Hardware discovery | Establish the initial PW6 baseline in `paperdrop-probe` | Prior reports available |
| 1. Integration foundation | Select upstream, extract the radio contract, build and run read-only diagnostics on PW6 | Complete on the target |
| 2A. Stock AWDL radio transport | Evaluate the built-in userspace radio interfaces | Stock-only path blocked. [Findings](docs/milestones/milestone-2-stock-radio.md) |
| 2B. Driver-assisted AirDrop MVP | Port the bounded KODrop backend and publish Apple transfers under `/mnt/us/documents` | TXT and EPUB transfers verified on PW6; collision behavior exercised |
| 3. Native Kindle application | Standalone E-Ink UI, touch acceptance, actual progress, sequential transfers, cancellation, graceful EXIT, and KUAL launch | Offline implementation and ARM build complete; hardware acceptance pending. [Status](docs/milestones/milestone-3-native-application.md) |
| 4. Reliability and distribution | Broader hardware/firmware validation, update recovery, power testing, and release packaging | Pending |

[Milestone 1 results](docs/milestones/milestone-1-results.md) · [Milestone 2B results](docs/milestones/milestone-2b-results.md) · [Radio research backlog](docs/architecture/driver-strategy.md)
