# PaperDrop MVP — Milestone 2B: KODrop Driver-Assisted Radio Backend Port

## 1. Objective

Port the proven KODrop driver-assisted wireless backend to Kindle PW6 firmware 5.17.1.0.4 and integrate it with PaperDrop's existing Owly-based architecture.

The strategic objective remains:

```text
iPhone / MacBook
    |
    | Native Apple AirDrop
    |
    v
Kindle PW6
    |
    v
/mnt/us/documents/
```

Prioritize adapting an existing working implementation over further speculative wireless research.

The primary deliverable is a functional, firmware-matched AWDL radio backend for PaperDrop.

If all necessary capabilities become available during this milestone, proceed toward the first native AirDrop transfer at a separate, explicit approval boundary.

## 2. Current State

PaperDrop's integration foundation exists.

Milestone 2A established that the investigated stock-userspace interfaces cannot supply all operations required by Owly.

In particular:

- Generic Data RX works through the vendor monitor interface.
- The monitor RX path filters management frames.
- The monitor netdev provides no TX callback.
- The normal Ethernet TX path does not preserve raw AWDL frames.
- Standard management TX cannot transmit Data frames.
- The alternative P2P Action RX path remains unverified.

KODrop demonstrates that these limitations can be addressed on the same Kindle model using firmware-specific kernel helpers.

Do not repeat the completed stock-radio investigation unless new evidence establishes a materially different approach.

## 3. Reference Repositories

### Primary project

https://github.com/num13ru/paperdrop

### Existing hardware research

https://github.com/num13ru/paperdrop-probe

### Reference implementation

https://github.com/hmcneill46/kodrop.koplugin

Previously inspected KODrop revision:

`adf07cb79b44ffb9405a08ed1c97a0d4debb46a6`

### Protocol upstream

https://github.com/t4t5/owly

KODrop's documented Owly revision:

`9a676e11d011c34ea32798a2541f2b1eeb66e731`

Review the actual checked-out revisions before beginning implementation.

Do not silently update the existing PaperDrop Owly dependency.

### Required reading

- PaperDrop's radio contract.
- PaperDrop's Milestone 1 results.
- `docs/milestones/milestone-2-stock-radio.md`
- KODrop `docs/BACKEND.md`
- KODrop `docs/DEVELOPMENT.md`
- KODrop native helper sources.
- KODrop RX, TX, channel, TUN and lease documentation.
- KODrop backend integration code.
- KODrop runtime lifecycle and recovery implementation.

## 4. Target Platform

### PaperDrop target

- Kindle Paperwhite 12th Generation / PW6.
- Firmware 5.17.1.0.4.
- Kernel 5.15.41-lab126.
- ARMv7 Linux.
- Stock Amazon `wlan_drv_gen4m`.
- Existing jailbreak.
- Existing KUAL environment.
- Existing mtp-rs deployment tooling.

Verify the exact target identity against collected evidence.

### KODrop reference platform

- Kindle PW6 / Bellatrix.
- Firmware 5.18.1.
- Kernel 5.15.41-lab126.

A matching kernel release string does not establish binary compatibility.

## 5. Scope Expansion

This milestone introduces a driver-assisted strategy.

Authorized development scope:

- Offline kernel module source analysis.
- Firmware-specific module source adaptation.
- Reproducible kernel module compilation.
- Kernel ABI compatibility verification.
- Integration of the helper interfaces into PaperDrop.
- Offline testing.
- Read-only target preflight.

The following operations require separate explicit operator approval:

- Loading a newly built kernel module.
- Starting an active radio session.
- Changing temporary Wi-Fi state.
- Transmitting experimental frames.
- Starting native AirDrop interoperability tests.

Permanent system modifications remain out of scope.

## 6. Non-Negotiable Constraints

- Do not upgrade or downgrade Kindle firmware.
- Do not replace the stock kernel.
- Do not replace the stock wireless driver.
- Do not modify radio firmware.
- Do not modify protected kernel or driver executable memory.
- Do not install persistent boot services.
- Do not disable kernel module version checks.
- Do not force-load incompatible modules.
- Do not fabricate or blindly substitute symbol CRC values.
- Do not introduce USBNetwork or SSH deployment infrastructure.
- Preserve the existing mtp-rs and KUAL workflow.
- Preserve the existing PaperDrop and PaperPad installations.
- Restrict wireless tests to owned equipment in a controlled environment.
- Preserve the reference implementation's resource limits, validation and recovery protections.
- Require explicit approval before each new class of active experiment.

Follow all existing global and project AGENTS.md instructions.

Use Nix for tooling whenever practical.

## 7. Repository Strategy

Perform production integration in `paperdrop`.

Keep `paperdrop-probe` as the existing hardware research and evidence repository.

Do not create a third repository for native helpers at this stage.

Suggested additions:

```text
paperdrop/
├── crates/
│   ├── paperdrop/
│   └── paperdrop-radio/
├── native/
│   ├── rx-helper/
│   ├── tx-helper/
│   └── profiles/
│       └── pw6-5.17.1.0.4/
├── scripts/
│   ├── build-native.sh
│   ├── verify-native.sh
│   └── deploy.sh
├── docs/
│   ├── architecture/
│   └── milestones/
├── licenses/
└── flake.nix
```

Adapt this structure to the existing repository.

Do not replace established project conventions unnecessarily.

Keep firmware-specific constants, build metadata and compatibility information isolated from general AWDL logic.

## 8. Phase 2B.1 — Reference Implementation Audit

Inspect the complete KODrop native backend.

Identify the minimum components required for its successful router-free AirDrop implementation.

Produce a component inventory covering:

- RX kernel helper.
- TX kernel helper.
- Vendor monitor activation.
- Native helper userspace interfaces.
- Channel lifecycle.
- TUN networking.
- Owly Air integration.
- Owly Netif integration.
- Receiver lifecycle.
- Recovery watchers.
- Wi-Fi manager handling.
- Temporary power management settings.
- Resource limits.
- Session leases.
- Firmware identity guards.

For each component, classify:

- Reusable without modification.
- Reusable after target-specific adaptation.
- Already implemented by PaperDrop.
- KOReader-specific and unnecessary.
- Requires further verification.

Inspect actual source code rather than relying exclusively on historical research documents.

Prefer the final working backend over earlier experimental paths.

Do not port the KOReader Lua frontend.

Do not rewrite working C kernel components in Rust merely for language consistency.

### Deliverable

`docs/architecture/kodrop-port-analysis.md`

Include a dependency graph, selected upstream revisions and a concise reuse strategy.

## 9. Phase 2B.2 — Exact Target Kernel Build Environment

This is the first major technical gate.

Recover the exact build requirements of the running PW6 kernel.

Investigate:

- Amazon's firmware-matched kernel source bundle.
- Recorded source archive checksums.
- Exact kernel configuration.
- Kernel release and local version.
- Compiler version and relevant flags.
- ARM EABI and floating-point conventions.
- Module versioning configuration.
- Kernel module signature requirements.
- Required generated headers.
- Required symbol version information.
- Availability of Module.symvers or equivalent exact-target evidence.

Reuse the source bundle already investigated during paperdrop-probe and Milestone 2A.

Determine whether the published kernel source and available target evidence are sufficient to build compatible external modules.

Do not assume that `make modules_prepare` alone generates all information required by CONFIG_MODVERSIONS.

Do not claim ABI compatibility based solely on a successful module compilation.

Create a reproducible build environment using Nix where practical.

Kernel compilation may use a different toolchain from the Rust userspace build.

Keep these toolchains explicitly separated.

### Deliverable

`docs/architecture/pw6-kernel-build-environment.md`

Include:

- Source provenance.
- Exact configuration provenance.
- Toolchain selection.
- Build commands.
- Generated artifact metadata.
- Missing build prerequisites.

If the exact kernel environment cannot be reproduced, identify the specific missing evidence before implementing device-side changes.

## 10. Phase 2B.3 — Kernel Module ABI Compatibility

Inspect the published KODrop helper modules and the actual target kernel evidence.

The previous audit established a mismatch for `init_net`:

| Symbol | Target PW6 | Reference KODrop |
| --- | --- | --- |
| module_layout | 0xa7a44e3d | 0xa7a44e3d |
| init_net | 0xc4f94887 | 0xa2866cdf |

These values are starting evidence, not replacements for a correct build environment.

Revalidate them against the exact artifacts.

Identify every external symbol required by both helpers.

For each symbol, determine:

- Whether it exists on the target.
- Whether it is exported.
- Expected symbol version.
- Required configuration.
- Whether the reference module uses the same interface.
- Whether the symbol can be validated against exact-target evidence.

Account for the fact that the installed stock driver imports only a subset of the helpers' required kernel symbols.

Do not treat matching CRCs for shared imports as sufficient coverage.

Separately validate private wireless-driver interfaces and assumptions that are not protected by normal kernel module versioning.

### Deliverable

`docs/architecture/pw6-helper-abi-compatibility.md`

Include a complete compatibility matrix.

Classify unresolved requirements explicitly.

Do not load any module during this phase.

## 11. Phase 2B.4 — Firmware-Specific RX/TX Helper Port

Adapt the KODrop helper source code to the exact 5.17.1.0.4 target.

Start from the reference implementation rather than creating new kernel modules from scratch.

### RX helper

Determine which target-specific assumptions require adaptation.

Preserve:

- Exact driver identity validation.
- Input and output validation.
- Bounded observation.
- Resource ownership.
- Session expiration.
- Cleanup behavior.
- Restrictions on frame selection and processing.

The intended result is a supported source of AWDL-relevant management frames for PaperDrop.

Do not expand the helper into a general-purpose wireless interception interface.

### TX helper

Determine which target-specific assumptions require adaptation.

Preserve:

- Exact driver identity validation.
- Input validation.
- Frame size limits.
- Transmission budgets.
- Rate limits.
- Session expiration.
- Resource ownership.
- Cleanup behavior.

The intended result is transmission support for frames required by the existing AWDL implementation.

Do not add arbitrary firmware command execution or unrelated wireless transmission functionality.

### Target-specific profile

Create an explicit compatibility profile for firmware 5.17.1.0.4.

Record:

- Firmware identifier.
- Kernel identifier.
- Stock driver SHA-256.
- Required helper build identity.
- Required kernel configuration.
- Validated driver interfaces.
- Unresolved assumptions.

Unsupported or unknown firmware must be rejected before active operation.

Do not weaken the reference guards merely to make the port load.

## 12. Phase 2B.5 — Native Build and Offline Verification

Build both adapted kernel helpers against the verified target environment.

Inspect produced artifacts using appropriate ELF and kernel module tooling.

Validate:

- ELF class and architecture.
- Module metadata.
- Vermagic.
- Symbol imports.
- Symbol version records.
- Relocations.
- Module dependencies.
- Target-specific compatibility guards.
- Licensing metadata.
- Artifact hashes.

Run applicable upstream tests and additional target-specific offline checks.

Compare the newly built modules with the reference implementation.

Explain material differences.

Do not claim successful loading or radio functionality based on offline inspection.

### Deliverables

- Firmware-matched RX helper build.
- Firmware-matched TX helper build.
- Reproducible build procedure.
- Artifact checksum manifest.
- Compatibility verification report.

If the build remains blocked, stop at the exact unresolved dependency rather than bypassing compatibility checks.

## 13. Phase 2B.6 — Integrate the KODrop Radio Backend

Review PaperDrop's current integration architecture.

Determine whether it is more efficient to:

1. Adapt the existing PaperDrop radio layer using KODrop's proven backend components.
2. Reuse the relevant KODrop backend modules more directly.
3. Maintain a minimal, documented adaptation of both implementations.

Prefer whichever approach minimizes new protocol and hardware-dependent code.

Integrate the required interfaces into the existing Owly Air and Netif contracts.

Required capabilities:

- Data RX.
- Management RX.
- Management TX.
- Data TX.
- Channel control.
- Timing metadata.
- Virtual IPv6 networking.
- Radio lifecycle.
- Error propagation.
- Cancellation and cleanup.

Preserve explicit missing-capability reporting.

Do not report an operation as verified until it has actual target-side evidence.

Review KODrop's upstream portability patches, including those affecting musl compatibility and safe file placement.

Reuse applicable fixes where they remain necessary for PaperDrop's selected upstream revision.

Avoid maintaining two independent AWDL state machines.

## 14. Phase 2B.7 — Radio Session Lifecycle

Reuse the reference implementation's proven exclusive radio session architecture where compatible.

PaperDrop does not need to preserve infrastructure Wi-Fi connectivity during AirDrop reception.

The required behavior is:

```text
Normal Kindle Wi-Fi
        |
        v
Explicit PaperDrop start
        |
        v
Save original device state
        |
        v
Prepare temporary radio session
        |
        v
Start AWDL transport
        |
        v
AirDrop receive window
        |
        v
Stop / expiry / failure
        |
        v
Remove owned temporary resources
        |
        v
Restore normal Kindle Wi-Fi
```

Investigate the exact 5.17.1.0.4 equivalents of the reference runtime's:

- Wi-Fi control properties.
- Power management properties.
- Wi-Fi manager lifecycle.
- Router disconnection.
- Vendor monitor lifecycle.
- Channel management.
- TUN lifecycle.
- Helper ownership.
- Independent recovery process.
- Session state storage.

Do not blindly copy firmware-specific service names, property behavior or filesystem assumptions.

Preserve independent recovery protection.

Recovery must not depend solely on the health of the main Rust receiver process.

Do not remove the reference implementation's lease protections or resource limits.

A kernel crash or firmware hang may defeat userspace recovery; document this limitation explicitly.

Use a bounded, explicitly started session for the first PoC.

Continuous background reception is not required.

## 15. Phase 2B.8 — Channel and Virtual Networking Integration

Reuse the reference implementation's validated channel-management approach where supported by the target.

KODrop documents router-free operation using AWDL-relevant channel 44 and an existing remain-on-channel mechanism.

Treat this as a target-specific integration candidate.

Validate:

- Regulatory permissions.
- Supported channel configuration.
- Required channel events.
- Actual channel readiness.
- Session expiration behavior.
- Cancellation.
- Restoration of original radio settings.

Do not assume that a successful command response establishes actual radio readiness.

Review the reference TUN configuration and Owly Netif integration.

Determine the required relationship between:

- Local wireless MAC identity.
- IPv6 link-local address.
- AWDL interface identity.
- Virtual network interface.
- Interface-scoped communication.

Do not continue using the PaperDrop-Lab 2.4 GHz configuration merely because it was suitable for the previous generic RX experiments.

The final receiver must operate without an infrastructure access point.

## 16. Phase 2B.9 — Licensing and Provenance

Review the applicable license of every reused component.

The KODrop RX and TX helper sources designate GPL-2.0-only.

Preserve their copyright and license notices.

Maintain the corresponding modified source code and build instructions in accordance with applicable distribution obligations.

Preserve Owly's applicable MIT notices.

Do not assume the license of one KODrop component automatically covers every other file in the repository.

Document:

- Upstream source revisions.
- Reused files and components.
- Local changes.
- Applicable licenses.
- Required notices.
- Native module build provenance.

Do not commit proprietary Amazon driver binaries or unrelated proprietary firmware artifacts.

## 17. Phase 2B.10 — Read-Only Target Preflight

Deploy the new build and compatibility manifest through the existing mtp-rs tooling.

Do not load modules automatically.

Perform read-only checks on PW6:

- Firmware identity.
- Kernel identity.
- Stock driver fingerprint.
- Native payload checksums.
- Required module compatibility evidence.
- Required privileges.
- Available kernel interfaces.
- Existing module state.
- Existing network state.
- Available private session storage.
- Existing recovery markers.
- Destination storage availability.

Confirm that the normal Kindle Wi-Fi remains operational.

Confirm that the existing paperdrop-probe and PaperPad installations remain unaffected.

### Deliverable

`docs/milestones/milestone-2b-preflight.md`

Present:

- Verified prerequisites.
- Remaining uncertainties.
- Planned first active test.
- Expected side effects.
- Recovery limitations.
- Explicit readiness decision.

Stop at the module-loading approval boundary.

## 18. Phase 2B.11 — Controlled Hardware Validation

Execute only after explicit operator approval.

Use a staged validation sequence.

### Stage A — Module lifecycle

Verify that the target-matched helpers can be loaded and removed without unexpected errors.

Confirm the expected driver compatibility checks and normal cleanup.

Do not force-load a rejected module.

Do not combine the initial module lifecycle test with a full AirDrop session.

### Stage B — Radio readiness

Verify the adapted radio session lifecycle, temporary channel preparation, monitor interface and virtual networking.

Confirm that owned temporary resources can be removed and the original network state restored.

### Stage C — AWDL radio capabilities

Validate the required RX and TX operations using owned Apple equipment and the reference implementation's bounded test mechanisms.

Where appropriate, use an independent observer to confirm actual over-the-air behavior.

Distinguish:

- Userspace request acceptance.
- Driver acceptance.
- Firmware completion.
- Actual peer reception.
- Bidirectional communication.

A successful command or driver return value alone is not sufficient proof.

### Stage D — AWDL integration

Once the required radio capabilities are established, run the existing Owly integration.

Verify:

- Apple peer discovery.
- Required AWDL frame reception.
- Link initialization.
- Bidirectional IPv6 communication.
- Stable radio session.
- Clean shutdown.

Do not invent a new AWDL implementation to compensate for an unresolved hardware problem.

Each stage must have an explicit acceptance result.

Stop if the driver or recovery state becomes uncertain.

Do not automatically repeat failed active experiments.

## 19. Phase 2B.12 — Opportunistic Native AirDrop PoC

If Stage D succeeds and the receiver integration is ready, prepare the first end-to-end file transfer without creating unnecessary additional infrastructure.

Require separate approval before execution.

Test scenario:

- Start PaperDrop on PW6.
- Confirm that the Kindle is not associated with an infrastructure access point.
- Open the native macOS AirDrop interface.
- Discover PaperDrop.
- Select the Kindle recipient.
- Transfer one small, non-sensitive test file.
- Save the completed file under `/mnt/us/documents/`.
- Verify SHA-256 against the original.
- Stop PaperDrop.
- Verify restoration of the original Kindle Wi-Fi functionality.

Use the existing safe file reception implementation.

Require explicit user acceptance or an explicitly enabled, bounded receive window.

Do not open received URLs or execute received files.

Do not require KOReader.

Do not substitute a custom development sender for native Apple interoperability evidence.

A successful development-client transfer may be useful diagnostic evidence, but is not the final MVP acceptance result.

Test iPhone native AirDrop separately after the macOS path succeeds.

Do not claim iOS compatibility before it is verified.

If a complete native transfer succeeds, record the corresponding MVP evidence immediately rather than requiring artificial intermediate milestones.

## 20. Operator Instructions

All hardware procedures must use the existing Kindle deployment workflow.

For each manual step, provide:

1. Device on which the operation must be performed.
2. Exact command or UI action.
3. Expected output.
4. Whether Codex is performing another operation concurrently.
5. What the operator must do next.
6. What to do if the result differs.

Clearly separate MacBook, Kindle and OpenWrt instructions.

Do not ask the operator to manually coordinate unspecified timing windows.

Codex should prepare artifacts, commands, validation and evidence retrieval wherever possible.

The operator should only perform actions requiring physical device access or explicit approval.

## 21. Decision Gates

### TARGET_KERNEL_ABI_READY

The target kernel build environment and all required helper ABI dependencies are sufficiently verified.

Proceed to native helper build and adaptation.

### HELPER_PORT_READY

Both firmware-specific helper modules build successfully, pass offline checks, and retain required safety guards.

Proceed to read-only target preflight.

### HELPER_RUNTIME_VERIFIED

Both modules load and unload successfully on the exact target, and required temporary resources are correctly managed.

This does not establish wireless interoperability.

### RADIO_BACKEND_VERIFIED

The adapted backend supplies the operations required by Owly, with appropriate runtime and over-the-air evidence.

Proceed to AWDL integration.

### AWDL_LINK_VERIFIED

PaperDrop establishes bidirectional AWDL communication with an owned Apple device.

Proceed to native AirDrop file reception.

### NATIVE_AIRDROP_MVP_VERIFIED

A native Apple sender discovers PaperDrop and successfully transfers a file directly to PW6.

The received file matches its source hash and normal Kindle Wi-Fi functionality is restored afterward.

### BLOCKED_BY_KERNEL_ABI

Required exact-target kernel build or symbol compatibility evidence remains unavailable.

Document the exact missing requirement.

Do not bypass kernel compatibility protections.

### BLOCKED_BY_DRIVER_COMPATIBILITY

The reference helper implementation depends on an internal wireless-driver interface that cannot yet be validated or adapted for this firmware.

Document the specific incompatibility.

### RECOVERY_REQUIRED

The state of the driver, helper modules, wireless resources or device recovery is uncertain.

Stop active testing and preserve evidence.

Do not automatically retry.

## 22. Documentation

Create or update:

- `README.md`
- `ROADMAP.md`
- `docs/architecture/kodrop-port-analysis.md`
- `docs/architecture/pw6-kernel-build-environment.md`
- `docs/architecture/pw6-helper-abi-compatibility.md`
- `docs/milestones/milestone-2b-preflight.md`
- `docs/milestones/milestone-2b-results.md`
- Applicable license and upstream provenance files.

Keep documentation proportional to the actual engineering work.

Do not generate large research reports when a concise implementation note and reproducible evidence are sufficient.

Distinguish:

- Reference implementation evidence.
- PaperDrop offline verification.
- Actual PW6 runtime verification.
- Actual native Apple interoperability.

## 23. Out of Scope

- Firmware upgrade or downgrade.
- Custom Kindle kernel.
- Stock wireless driver replacement.
- Radio firmware modification.
- Kernel memory patching.
- Forced module loading.
- Persistent system changes.
- Additional jailbreak infrastructure.
- USBNetwork.
- SSH deployment.
- External wireless adapters.
- Mac relay services.
- LAN file-transfer fallback.
- KOReader frontend port.
- E-Ink GUI.
- Background reception.
- Sending files from Kindle.
- Support for additional Kindle generations.

## 24. Definition of Done

Milestone 2B is successfully completed when:

- The KODrop backend reuse strategy is implemented.
- Exact-target helper modules are built and validated.
- The required helper interfaces are integrated with PaperDrop.
- Radio session lifecycle and recovery are implemented.
- Required AWDL radio capabilities are verified on the physical PW6.
- Normal Kindle Wi-Fi functionality is restored after testing.

A specific ABI or driver compatibility blocker may conclude the current investigation, but must not be reported as a successful backend port.

Native AirDrop transfer is a stretch goal within this milestone and should be attempted if the preceding gates succeed.

## 25. Execution Strategy

Begin with Phases 2B.1–2B.3.

Prioritize resolving the exact kernel build and module compatibility requirements before substantial application development.

Reuse KODrop's working implementation wherever possible.

Avoid:

- Repeating the stock-radio investigation.
- Reimplementing AWDL.
- Reimplementing AirDrop.
- Building unnecessary diagnostic frameworks.
- Creating additional repositories.
- Introducing additional intermediate milestones without a concrete blocker.

Proceed with implementation and offline verification without unnecessary approval requests.

Stop at the first device-state-changing approval boundary.

The strategic objective is the first native AirDrop file received by PaperDrop on Kindle PW6 firmware 5.17.1.0.4.

Do not lose sight of this objective.
