# Milestone 2B — Continue with a Minimal KODrop Port

Continue from commit:

`406a4ada89afd3b8c451fb44409fb3a593e4a39f`

## Strategic Correction

The goal is to deliver a working native AirDrop application on Kindle PW6 firmware 5.17.1.0.4.

The goal is NOT to:

- Reconstruct the entire Amazon kernel build environment.
- Build a complete Kindle kernel.
- Recover every exported kernel symbol.
- Reverse-engineer the complete MediaTek driver.
- Develop a general-purpose Kindle kernel SDK.

Treat kernel and driver compatibility work strictly as a dependency of the KODrop port.

## Implementation Strategy

### 1. Start from the working KODrop implementation

Reuse the existing RX helper, TX helper, radio backend, session lifecycle, channel management and Owly integration.

Preserve their safety checks, resource limits, cleanup behavior and applicable licenses.

Do not reimplement working components.

### 2. Resolve only the required kernel ABI

Use the existing compatibility report as the dependency inventory.

Current evidence:

- 63 required kernel symbol dependencies.
- 38 matching symbol versions.
- One known target-specific version mismatch.
- 24 remaining symbol dependencies requiring target evidence.

Recover only the missing information needed to build compatible helpers.

Prefer existing target artifacts, stock modules, the original kernel image and available firmware-matched source material.

Do not require a complete kernel build or complete Module.symvers if a smaller, independently verified external-module build environment is sufficient.

The missing CFA Kconfig must not be treated as an automatic blocker for all external-module development.

Do not fabricate ABI information, weaken compatibility checks or force-load modules.

### 3. Adapt only the driver dependencies used by KODrop

Use the existing KODrop helper source as the specification of required functionality.

Identify the minimum target-specific compatibility changes.

For each required interface, establish sufficient evidence that the target implementation preserves the necessary semantics, data layout and resource ownership.

Do not expand the investigation to unrelated driver functionality.

Do not assume that changing offsets or matching instruction bytes alone establishes compatibility.

### 4. Build the actual helpers

Prioritize producing firmware-matched RX and TX helper artifacts.

Resolve build failures individually.

Keep the exact target configuration and required ABI evidence.

Do not spend time reconstructing unrelated kernel subsystems.

### 5. Integrate with PaperDrop

Reuse the existing PaperDrop application foundation.

Integrate the adapted KODrop backend with the current Owly implementation.

Preserve:

- Nix-based development.
- Existing ARMv7 toolchain.
- mtp-rs deployment.
- KUAL execution.
- Safe file storage.
- Temporary radio sessions.
- Normal Kindle Wi-Fi restoration.

### 6. Validate incrementally

Perform offline compatibility checks first.

Prepare the smallest justified hardware test for each remaining integration dependency.

Require explicit approval before loading new kernel modules or starting active wireless experiments.

Do not force-load rejected modules or disable kernel compatibility protections.

Avoid creating a separate research milestone for every resolved dependency.

### 7. Reach the actual MVP

As soon as the required radio backend is functional, proceed to the native AirDrop acceptance test.

The target user experience is:

MacBook / iPhone → Share → AirDrop → Kindle

The received file must be saved under:

`/mnt/us/documents/`

Verify file integrity and restoration of normal Wi-Fi functionality.

Do not defer a possible end-to-end transfer merely because unrelated research questions remain unresolved.

## Execution Rules

- Continue implementation rather than producing another feasibility-only report.
- Prefer working upstream code over speculative alternatives.
- Resolve concrete blockers as they arise.
- Keep documentation concise and implementation-oriented.
- Do not introduce additional repositories.
- Do not propose firmware migration as a substitute for the requested port.
- Do not modify the stock kernel, stock wireless driver or radio firmware.
- Stop only at a concrete unresolved technical dependency or an explicit hardware approval boundary.

## Definition of Done

Milestone 2B succeeds when the KODrop-derived radio backend works on PW6 firmware 5.17.1.0.4.

The ultimate acceptance criterion is a real file received through native Apple AirDrop.

Every investigation must directly contribute to that outcome.
