# PaperDrop roadmap

| Milestone | Outcome | Status |
| --- | --- | --- |
| 0. Hardware discovery | Establish the initial PW6 baseline in `paperdrop-probe` | Prior reports available |
| 1. Integration foundation | Select upstream, extract the radio contract, build and run read-only diagnostics on PW6 | Complete on the target |
| 2A. Stock AWDL radio transport | Evaluate the built-in userspace radio interfaces | Stock-only path blocked. [Findings](docs/milestones/milestone-2-stock-radio.md) |
| 2B. Driver-assisted AirDrop MVP | Port the bounded KoDrop backend and publish Apple transfers under `/mnt/us/documents` | Timed TXT and EPUB reception and existing-name refusal verified on PW6 |
| 3. Native Kindle application | Standalone E-Ink UI, touch acceptance, actual progress, sequential transfers, cancellation, graceful EXIT, and KUAL launch | Offline implementation and ARM build complete; hardware acceptance pending. [Status](docs/milestones/milestone-3-native-application.md) |
| 4. Public release readiness | Public documentation, demo preparation, and a release candidate for the existing PW6 target | Documentation and local build prepared. Interactive hardware acceptance and release archive pending. [Readiness](docs/release-readiness.md) |

[Milestone 1 results](docs/milestones/milestone-1-results.md) · [Milestone 2B results](docs/milestones/milestone-2b-results.md) · [Radio research backlog](docs/architecture/driver-strategy.md)
