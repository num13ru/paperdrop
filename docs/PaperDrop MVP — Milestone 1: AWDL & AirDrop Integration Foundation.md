# PaperDrop MVP — Milestone 1: AWDL & AirDrop Integration Foundation

## 1. Product Vision

PaperDrop is a native AirDrop receiver for jailbroken Kindle devices, initially targeting Kindle Paperwhite 12th Generation (PW6).

The intended user experience is:

```text
iPhone / MacBook
    |
    | Share → AirDrop → Kindle
    |
    v
Kindle PW6
    |
    v
/mnt/us/documents/
```

PaperDrop must appear as a native recipient in the Apple AirDrop interface and receive files directly using the Kindle's built-in Wi-Fi hardware.

The final product must not depend on a companion application, cloud service, infrastructure access point, or external wireless adapter.

## 2. Milestone Objective

Establish the integration foundation for the native PaperDrop MVP.

Reuse an existing AWDL and AirDrop implementation wherever practical.

Determine the exact radio operations required by the selected upstream implementation and establish a minimal PW6-specific integration boundary.

Produce a reproducible ARMv7 application build that can be deployed and launched on the Kindle.

Do not require all missing wireless capabilities to be resolved during this milestone.

Milestone 1 is an integration milestone, not a claim of native AirDrop interoperability.

## 3. Project Separation

### paperdrop

The new product repository.

Responsibilities:

- Application lifecycle.
- AWDL integration.
- AirDrop receiver integration.
- PW6-specific radio integration.
- File reception and storage.
- Configuration.
- KUAL integration.
- Future E-Ink interface.

### paperdrop-probe

Existing research repository:

https://github.com/num13ru/paperdrop-probe

Responsibilities:

- Hardware capability verification.
- Driver reverse engineering.
- Experimental wireless operations.
- Hardware regression tests.
- Evidence collection.

Do not migrate the entire diagnostic application into PaperDrop.

Reuse proven implementation components where appropriate, with explicit provenance and compatible licensing.

Future investigations in `paperdrop-probe` should address concrete requirements identified by PaperDrop.

## 4. Target Environment

### Development host

- macOS on Apple Silicon.
- Nix-based reproducible development environment.
- Rust.
- Existing `mtp-rs` tooling.

### Target device

- Kindle PW6.
- Firmware 5.17.1.0.4.
- Stock `wlan_drv_gen4m` wireless driver.
- ARMv7 hard-float userspace.
- Existing jailbreak and KUAL environment.
- Built-in Wi-Fi hardware.

Previously verified Rust target:

`armv7-unknown-linux-musleabihf`

Confirm that the selected upstream dependencies support this target.

Do not assume that successful compilation of paperdrop-probe guarantees successful compilation of the complete AWDL and AirDrop stack.

### Laboratory environment

- Owned Apple Silicon MacBook.
- Owned iPhone.
- Dedicated OpenWrt Mi Router 4C.
- PaperDrop-Lab wireless network.
- Channel 6, HT20.

The laboratory access point is experimental infrastructure only. It must not become a runtime dependency of the final PaperDrop MVP.

## 5. Existing Hardware Evidence

Review the latest paperdrop-probe research reports and implementation.

Initial capability baseline:

| Capability | Current evidence |
| --- | --- |
| Static ARMv7 Rust execution | Verified |
| MTP deployment | Verified |
| KUAL execution | Verified |
| Root privileges | Verified |
| AF_PACKET | Verified |
| Generic Netlink / nl80211 | Verified |
| IPv6 link-local configuration | Verified |
| TUN device access | Verified |
| TAP interface creation | Not verified |
| Standard nl80211 monitor creation | Unsupported |
| Vendor monitor activation | Verified |
| Vendor monitor deactivation | Verified |
| Radiotap interface creation | Verified |
| Generic Data and QoS Data RX | Verified |
| AWDL-specific Data RX | Not verified |
| Management RX through monitor interface | Filtered by installed driver |
| Alternative Management RX | Unresolved |
| Management TX | Candidate path identified |
| Raw Data TX | Unresolved |
| TSFT availability | Observed |
| TSFT semantics and accuracy | Unresolved |
| Channel control | Not verified |
| Standard Linux BLE support | Unavailable |
| Managed Wi-Fi restoration | Verified in previous experiments |

Validate this baseline against the latest available evidence.

Do not repeat completed hardware experiments.

## 6. Engineering Constraints

Follow existing global and project-level AGENTS.md instructions.

- Prefer Nix for dependency and tool provisioning.
- Do not install host-level software without explicit approval.
- Pin upstream dependencies and toolchain inputs.
- Do not modify the Kindle root filesystem.
- Do not replace system binaries.
- Do not introduce USBNetwork.
- Do not introduce SSH deployment infrastructure.
- Use the existing mtp-rs and KUAL workflow.
- Do not replace or reload the Wi-Fi driver.
- Do not load experimental kernel modules.
- Do not modify radio firmware.
- Do not perform new active wireless experiments without approval.
- Do not claim successful hardware operations based on mocks or compile-time evidence.

Driver-assisted and modified-driver approaches remain potential future strategies.

They are not authorized for implementation or deployment during Milestone 1.

## 7. Phase 1.1 — Upstream Implementation Selection

Evaluate Owly as the preferred integration candidate:

https://github.com/t4t5/owly

Also review relevant alternatives when needed:

- https://github.com/seemoo-lab/owl
- https://github.com/seemoo-lab/opendrop
- https://github.com/ayourtch-llm/opendrop-rs
- https://github.com/TurcanS/samara

Investigate the reported Kindle PW5 AirDrop implementation by katadelos:

https://github.com/katadelos

Determine whether its implementation, driver modifications, technical notes, or related source code are publicly available.

Treat the reported PW5 result as prior art, not proof of PW6 compatibility.

### Owly investigation

Inspect the actual upstream source tree.

Identify:

- Workspace members.
- Public library APIs.
- Radio implementation boundaries.
- AWDL state machine.
- AirDrop receiver implementation.
- CLI and daemon integration.
- Driver profiles.
- Device capability detection.
- Radio lifecycle management.
- Virtual network interface requirements.
- Channel scheduling.
- Hardware timestamp requirements.
- BLE dependencies.
- System service dependencies.
- Native library dependencies.
- Supported Rust targets.
- Platform-specific code.
- Licensing obligations.

Do not assume that upstream crates expose stable or independently usable APIs.

Evaluate the following integration approaches:

### Approach A — Direct library integration

Use upstream Rust libraries directly where their interfaces permit.

### Approach B — Minimal upstream adaptation

Maintain a pinned fork or a small patch set exposing the required integration points.

### Approach C — Process integration

Reuse existing upstream executables and their machine-readable interfaces.

Avoid selecting this approach if it introduces unnecessary desktop services or deployment complexity on Kindle.

### Selection criteria

Prefer the approach that provides:

- Maximum reuse of existing protocol implementations.
- Minimum required upstream modifications.
- ARMv7 compatibility.
- Minimal platform-specific dependencies.
- Explicit radio integration boundaries.
- Maintainability against future upstream updates.

Do not implement AWDL or AirDrop from scratch unless evidence establishes that upstream reuse is impractical.

### Deliverable

`docs/architecture/upstream-selection.md`

Include the selected upstream revision, integration approach, rejected alternatives, and remaining uncertainties.

## 8. Phase 1.2 — Radio Requirement Extraction

Derive the minimum radio contract from the actual selected AWDL implementation.

Do not invent an abstraction before inspecting upstream call sites.

For every required operation, identify:

- Upstream caller.
- Expected input.
- Expected output.
- Required metadata.
- Timing constraints.
- Error semantics.
- Lifecycle requirements.
- Whether the operation is essential for the receive-only MVP.

Potential operations include:

- Radio initialization.
- Radio shutdown.
- Management frame reception.
- Management frame transmission.
- Data frame reception.
- Data frame transmission.
- Channel selection.
- Channel switching.
- Hardware timestamp acquisition.
- Host clock correlation.
- MAC address selection.
- Virtual interface creation.
- Link-state management.

Investigate protocol requirements beyond frame transmission itself:

- ACK behavior.
- Frame filtering.
- Retry behavior.
- FCS handling.
- Frame encapsulation.
- Channel availability.
- Regulatory constraints.
- IPv6 multicast.
- Interface-scoped traffic.
- Discovery requirements.

Determine which requirements are essential and which are implementation-specific.

For example, TAP may be required by the selected implementation without being a fundamental requirement of AWDL itself.

### Deliverable

`docs/architecture/radio-contract.md`

Include a requirement matrix:

| Operation | Upstream requirement | PW6 evidence | Candidate implementation | Status |
| --- | --- | --- | --- | --- |
| Radio start | | | | |
| Radio stop | | | | |
| Action RX | | | | |
| Action TX | | | | |
| Data RX | | | | |
| Data TX | | | | |
| Channel control | | | | |
| Timing | | | | |
| Virtual networking | | | | |
| Discovery | | | | |

Classify operations as:

- VERIFIED
- PARTIALLY_VERIFIED
- IMPLEMENTATION_CANDIDATE
- UNSUPPORTED_IN_TESTED_PATH
- UNRESOLVED
- NOT_REQUIRED

## 9. Phase 1.3 — Project Bootstrap

Create the PaperDrop Rust project.

Suggested repository structure:

```text
paperdrop/
├── AGENTS.md
├── README.md
├── ROADMAP.md
├── Cargo.toml
├── Cargo.lock
├── flake.nix
├── flake.lock
├── .cargo/
├── crates/
│   ├── paperdrop/
│   └── paperdrop-radio/
├── kindle-extension/
│   └── paperdrop/
├── scripts/
│   ├── build.sh
│   └── deploy.sh
├── tests/
└── docs/
    ├── architecture/
    │   ├── upstream-selection.md
    │   └── radio-contract.md
    └── milestones/
```

Adapt this structure to the selected upstream integration strategy.

Do not introduce unnecessary crates or architectural layers.

Keep `paperdrop-radio` inside the PaperDrop workspace initially.

Extract it into a separate repository only when a concrete reuse or maintenance requirement appears.

Configure:

- Rust toolchain.
- Host-side development.
- ARMv7 cross-compilation.
- Reproducible dependency resolution.
- Formatting.
- Linting.
- Tests.
- Release builds.
- Artifact verification.

Pin dependencies to known versions or revisions.

Use existing paperdrop-probe and PaperPad toolchain configurations as references.

Do not copy unresolved toolchain problems into the new project.

## 10. Phase 1.4 — ARMv7 Compatibility Spike

Build the selected upstream components for:

1. The supported development or reference platform.
2. ARMv7 Linux musl.

Determine whether the following dependencies introduce target limitations:

- Async runtime.
- TLS implementation.
- Cryptographic libraries.
- mDNS / DNS-SD.
- Netlink.
- Packet sockets.
- Virtual networking.
- BLE integration.
- Desktop service integration.
- Native C dependencies.

Investigate unnecessary default features.

Disable components not required for the receive-only MVP where supported.

Do not disable security-critical protocol functionality merely to make the build succeed.

Prefer a statically linked target executable when practical.

Inspect target artifacts for:

- ELF class.
- ARM architecture.
- Endianness.
- Hard-float ABI.
- ELF interpreter.
- Dynamic library dependencies.
- Binary size.

If the complete upstream stack cannot be cross-compiled, identify the exact dependency or source-level blocker.

Do not substitute a dummy implementation and report cross-compilation as successful.

### Deliverable

`docs/architecture/armv7-compatibility.md`

Include actual build commands, artifact metadata, dependency limitations, and reproducibility status.

## 11. Phase 1.5 — PW6 Radio Integration Foundation

Create the minimum integration required between PaperDrop and the selected AWDL implementation.

Prefer existing upstream interfaces.

Where an adapter is necessary, derive its contract from Phase 1.2.

Implement only capabilities supported by existing evidence.

Potentially reusable PW6 components:

- Driver identity checks.
- Recovered vendor WEXT ABI representation.
- Vendor monitor lifecycle management.
- Dynamic monitor netdev discovery.
- Packet socket integration.
- Radiotap parsing.
- IEEE 802.11 frame classification.
- Hardware timestamp extraction.
- Recovery marker handling.

Do not copy experimental measurement machinery that is unnecessary for the product.

Review the provenance and licensing of reused code.

### Capability handling

Represent missing operations explicitly.

Unavailable operations must return clear errors rather than silently succeeding.

Distinguish:

- Unsupported operation.
- Unverified operation.
- Missing implementation.
- Driver rejection.
- Timeout.
- Invalid device state.
- Recovery required.

Do not provide fake successful transmission or channel switching.

Do not activate the radio automatically during application startup while the integration remains incomplete.

## 12. Phase 1.6 — Test Radio Integration

Implement the minimum test transport necessary to exercise the upstream integration without physical wireless operations.

Prefer upstream test utilities if available.

Possible test mechanisms:

- In-memory frame transport.
- Deterministic frame fixtures.
- Simulated radio lifecycle.
- Injected clock source.
- Controlled failure responses.

Use these mechanisms to verify:

- Component initialization.
- Frame delivery between integration layers.
- Error propagation.
- Cancellation.
- Shutdown.
- Capability reporting.
- Correct handling of unavailable radio operations.

Do not build a complete simulated Wi-Fi environment.

Keep the test transport separate from the production PW6 integration.

Test mode must be clearly identifiable and must never be reported as native AirDrop operation.

## 13. Phase 1.7 — Receiver Application Foundation

Implement a minimal receive-only PaperDrop application.

Suggested application states:

```text
Idle
  |
  v
Checking capabilities
  |
  +--> Blocked
  |
  v
Initializing transport
  |
  v
Discoverable
  |
  v
Incoming transfer
  |
  v
Awaiting acceptance
  |
  v
Receiving
  |
  v
Completed
  |
  v
Stopping
  |
  v
Idle
```

Adapt the state model to the actual upstream integration.

Only enter states supported by real runtime evidence.

For example, the application must not report Discoverable when the AWDL transport is unavailable.

Implement:

- Configuration loading.
- Receiver identity.
- Capability reporting.
- Receiver lifecycle.
- Transfer event handling.
- Explicit acceptance or rejection.
- Error reporting.
- Graceful shutdown.
- Structured local logs.

Do not implement a graphical interface.

A terminal or JSON Lines interface is sufficient for the first MVP.

If the selected upstream implementation already provides suitable receiver lifecycle and event handling, reuse it rather than duplicating it.

## 14. Phase 1.8 — Safe File Reception

Prepare the file storage component independently of wireless transport.

Default target directory:

`/mnt/us/documents/`

Allow a configurable test directory on the development host.

Implement or reuse safe handling of received files.

Requirements:

- Validate incoming filenames.
- Reject absolute paths.
- Prevent path traversal.
- Prevent writes outside the configured destination.
- Handle filename collisions without silently overwriting existing files.
- Handle insufficient storage.
- Handle interrupted transfers.
- Handle malformed archives or metadata.
- Apply configurable transfer size limits.
- Stage incomplete files separately.
- Publish completed files only after successful validation.
- Avoid exposing partially received files as completed documents.

Account for destination filesystem limitations.

Do not rely exclusively on filename sanitization if upstream extraction can create directories, links, or other filesystem objects.

Review the selected upstream archive extraction implementation for these conditions.

Do not automatically convert EPUB, PDF, or other formats.

File reception and native Kindle document compatibility are separate concerns.

### Validation

Add host-side tests for:

- Successful file storage.
- Filename collisions.
- Invalid filenames.
- Path traversal attempts.
- Interrupted writes.
- Insufficient storage.
- Oversized files.
- Cleanup of incomplete transfers.

Verify received content using SHA-256 in controlled integration tests.

## 15. Phase 1.9 — Minimal Application CLI

Provide a small CLI suitable for development, diagnostics, and KUAL integration.

Suggested interface:

```text
paperdrop --version
paperdrop capabilities
paperdrop doctor
paperdrop receive
```

Adapt command names to existing upstream conventions where appropriate.

### capabilities

Report:

- Available radio operations.
- Verified capabilities.
- Missing hardware capabilities.
- Selected integration implementation.
- Target architecture.

### doctor

Perform read-only checks for:

- Device compatibility.
- Driver fingerprint.
- Required privileges.
- Required kernel interfaces.
- Destination directory accessibility.
- Available storage.
- Existing recovery state.

### receive

Prepare the receiver lifecycle.

Fail explicitly when mandatory radio capabilities are unavailable.

Do not silently fall back to LAN-based file transfer.

Do not activate the experimental radio automatically during Milestone 1.

### Logging

Use concise human-readable logs and structured machine-readable events where useful.

Avoid logging unnecessary personal identifiers or file contents.

## 16. Phase 1.10 — KUAL and MTP Deployment

Reuse the existing deployment approach established by paperdrop-probe.

Prepare a dedicated PaperDrop KUAL extension.

Initial menu:

```text
PaperDrop
├── Check capabilities
└── Show status
```

A receive entry may be prepared but must remain unavailable until the required radio integration is verified.

Do not expose an apparently functional AirDrop receiver that cannot establish an AWDL link.

Deployment requirements:

- Identify the intended Kindle using existing mtp-rs conventions.
- Verify artifact integrity.
- Install only under user-accessible storage.
- Avoid modifying the existing paperdrop-probe installation.
- Keep diagnostic and product extensions separate.
- Publish the KUAL menu only after required files are installed.
- Provide an uninstall procedure.
- Preserve existing Kindle configuration.

Deploy the Milestone 1 application only for read-only execution.

Verify:

- Successful ARMv7 binary execution.
- Version output.
- Capability reporting.
- Device identification.
- Driver fingerprint.
- Local logging.
- Report retrieval through MTP.

## 17. Phase 1.11 — Reference Integration Validation

Validate the selected upstream AWDL and AirDrop integration independently of the PW6 radio limitations.

Use upstream tests and existing test infrastructure first.

If suitable Linux hardware with a supported wireless adapter is available, document a reference interoperability experiment.

The reference experiment should establish:

- Upstream radio initialization.
- Native Apple device discovery.
- Transfer acceptance.
- File reception.
- File integrity.

This experiment is optional during Milestone 1 and requires appropriate hardware and approval.

Do not assume that:

- macOS can run the Linux radio implementation directly.
- A virtualized Linux network adapter exposes raw Wi-Fi operations.
- Successful compilation establishes radio compatibility.

If a physical reference platform is unavailable, report the limitation and continue with offline integration validation.

## 18. Phase 1.12 — Driver Strategy Assessment

Use the extracted radio contract to evaluate the remaining implementation strategies.

### Strategy A — Stock userspace integration

Combine available stock-driver interfaces.

Candidate paths:

- Vendor monitor Data RX.
- Alternative Management RX.
- Existing management transmission interfaces.
- Other reachable stock-driver data transmission mechanisms.

Identify the exact missing operation that prevents complete integration.

### Strategy B — Driver-assisted integration

Assess whether a minimal additional kernel component could supply missing operations.

Offline assessment only.

Determine:

- Required kernel symbols.
- Kernel ABI compatibility.
- Module build prerequisites.
- Required driver access.
- Firmware dependencies.
- Recovery limitations.

### Strategy C — Modified wireless driver

Investigate source availability and the reported PW5 precedent.

Determine whether a modified MediaTek driver could provide the required AWDL radio contract on PW6.

Distinguish:

- Source compatibility.
- Kernel compatibility.
- Chipset compatibility.
- Firmware protocol compatibility.
- Actual hardware support.

Do not implement or deploy either driver-assisted strategy during Milestone 1.

### Deliverable

`docs/architecture/driver-strategy.md`

Recommend the next investigation based on feasibility and engineering cost.

Do not treat the initial restriction against driver modifications as a permanent product requirement.

Any scope expansion requires separate approval.

## 19. Phase 1.13 — Hardware Research Backlog

Create a prioritized backlog of missing radio capabilities.

Each task must correspond to an actual upstream requirement.

Suggested initial tasks:

| Task | Objective |
| --- | --- |
| RADIO-001 | Establish a viable AWDL-compatible Data TX path |
| RADIO-002 | Verify receipt of required AWDL Action frames |
| RADIO-003 | Verify transmission of required management frames |
| RADIO-004 | Verify AWDL-specific Data RX |
| RADIO-005 | Establish required channel control |
| RADIO-006 | Validate timestamp semantics and clock correlation |
| RADIO-007 | Verify required virtual networking operations |
| RADIO-008 | Resolve minimum Apple discovery requirements |

Revise priorities based on the upstream analysis.

For each task, specify:

- Required operation.
- Upstream dependency.
- Existing evidence.
- Missing evidence.
- Smallest justified experiment.
- Acceptance criteria.
- Risk and recovery requirements.
- Repository responsible for implementation.

Experimental verification belongs in paperdrop-probe.

Production integration belongs in paperdrop.

Do not create further hardware investigation tasks without a concrete relationship to the MVP.

Do not require a separate sequential milestone for every minor hardware capability.

## 20. Testing Requirements

Perform all applicable checks using the pinned development environment.

Required validation categories:

- Formatting.
- Clippy.
- Unit tests.
- Integration tests.
- Upstream dependency compatibility.
- ARMv7 cross-compilation.
- ELF artifact inspection.
- File storage security tests.
- Missing capability handling.
- Receiver lifecycle tests.
- Read-only target execution.

Record actual commands and results.

Do not claim tests passed when they were skipped or blocked.

If a check cannot run, document the reason and its effect on milestone confidence.

## 21. Documentation

Create or update:

- README.md
- ROADMAP.md
- AGENTS.md
- docs/architecture/upstream-selection.md
- docs/architecture/radio-contract.md
- docs/architecture/armv7-compatibility.md
- docs/architecture/driver-strategy.md
- docs/milestones/milestone-1-results.md

The README must clearly distinguish:

- Implemented functionality.
- Verified hardware capabilities.
- Missing functionality.
- Native AirDrop interoperability status.

Do not advertise PaperDrop as a working AirDrop receiver before actual Apple-device interoperability is demonstrated.

## 22. Milestone Decision Gates

### INTEGRATION_FOUNDATION_READY

Use when:

- The upstream integration strategy is selected.
- Required radio operations are documented.
- The application and radio integration boundary exist.
- Relevant upstream components compile for the target.
- Host-side integration tests pass.
- Missing capabilities are handled explicitly.
- The ARMv7 application runs on PW6.
- MTP and KUAL deployment work.
- The hardware research backlog is actionable.

This is the expected successful Milestone 1 outcome.

It does not imply successful native AirDrop communication.

### FOUNDATION_PARTIALLY_READY

Use when substantial integration work is complete, but some required components remain blocked by identifiable build or architecture limitations.

Document the exact remaining work.

### UPSTREAM_INTEGRATION_BLOCKED

Use when the selected upstream implementation cannot reasonably be reused on the target.

Document the specific blocker and evaluate alternative integration approaches.

Do not begin a complete protocol reimplementation automatically.

### RADIO_BLOCKED

Record this as a separate hardware status when required radio operations remain unavailable.

Known radio limitations do not prevent successful completion of the integration foundation.

Do not conflate product scaffolding readiness with physical radio readiness.

## 23. Product Roadmap

### Milestone 0 — Hardware Discovery

Repository: paperdrop-probe.

Status: completed as an initial hardware investigation.

Remaining hardware questions become targeted product-driven research tasks.

### Milestone 1 — AWDL & AirDrop Integration Foundation

Repository: paperdrop.

Establish the integration architecture, upstream dependencies, application lifecycle, target build, and radio requirements.

### Milestone 2 — AWDL Radio Transport

Repositories: paperdrop-probe and paperdrop.

Resolve and integrate missing radio operations.

Completion requires evidence that the required wireless operations work on PW6.

### Milestone 3 — Bidirectional AWDL Interoperability

Repository: paperdrop.

Establish an actual AWDL connection with an owned Apple device.

Demonstrate discovery, synchronization, and bidirectional IPv6 communication.

### Milestone 4 — Native AirDrop MVP

Repository: paperdrop.

Receive the first file through the native Apple AirDrop interface.

### Milestone 5 — Kindle Application Experience

Repository: paperdrop.

Introduce the E-Ink interface, touch interaction, incoming transfer confirmation, progress display, and application usability improvements.

### Milestone 6 — Reliability and Distribution

Firmware compatibility, packaging, recovery improvements, power consumption, and regression testing.

## 24. Final MVP Acceptance Criteria

The product MVP is complete only when:

1. PaperDrop starts on Kindle PW6.
2. An owned iPhone or MacBook discovers Kindle through its native AirDrop interface.
3. The sender selects Kindle.
4. PaperDrop accepts the incoming transfer.
5. The file is received through the native AirDrop-compatible transport.
6. The completed file is stored in `/mnt/us/documents/`.
7. The received SHA-256 matches the original.
8. PaperDrop stops cleanly.
9. Normal Kindle Wi-Fi functionality is restored.
10. The transfer does not depend on an external access point, bridge, companion application, or cloud service.

Verify iOS and macOS interoperability separately.

The first successful Apple sender is sufficient for the initial PoC. Do not claim support for the other sender platform until tested.

## 25. Out of Scope for Milestone 1

- Complete AWDL radio implementation.
- Native AirDrop interoperability claims.
- New active wireless experiments.
- Raw frame transmission experiments.
- Kernel modifications.
- Kernel module deployment.
- Driver replacement.
- Firmware modifications.
- E-Ink rendering.
- Touch interaction.
- Background services.
- Contacts Only support.
- Sending files from Kindle.
- Multiple Kindle generations.
- Alternative file transfer protocols.
- LAN transfer fallback.
- macOS bridge.
- Cloud services.
- External wireless adapters.
- USBNetwork.
- SSH infrastructure.

## 26. Definition of Done

Milestone 1 is complete when:

- A dedicated PaperDrop repository exists.
- The selected upstream integration strategy is justified.
- Dependencies and upstream revisions are pinned.
- The required AWDL radio contract is documented.
- The application integration foundation is implemented.
- Verified PW6 components are reused where practical.
- Unimplemented radio operations fail explicitly.
- Safe file storage is implemented and tested.
- Target cross-compilation succeeds, or exact blockers are documented.
- The application can perform read-only checks on PW6.
- Existing MTP and KUAL tooling is reused.
- Product status and hardware status are clearly separated.
- The next radio research tasks are directly traceable to MVP requirements.

## 27. Execution Strategy

Begin by inspecting the repository, global development instructions, existing paperdrop-probe evidence, and upstream Owly source.

Select the integration approach before committing to a project architecture.

Prioritize the following sequence:

1. Upstream integration selection.
2. Radio contract extraction.
3. ARMv7 compatibility.
4. Minimal application and radio integration.
5. Host-side validation.
6. Read-only Kindle deployment.
7. Evidence-based hardware research backlog.

Avoid unnecessary framework development.

Do not repeat completed hardware research.

Do not implement speculative radio functionality.

Do not expand the diagnostic probe unless PaperDrop requires new hardware evidence.

Do not begin Milestone 2 automatically.

The strategic objective is a native AirDrop receiver on Kindle PW6, not a general-purpose wireless research framework.
