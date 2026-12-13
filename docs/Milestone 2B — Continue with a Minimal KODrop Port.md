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

## Hardware Acceptance — 2026-12-13

Target: Kindle Paperwhite PW6 `GN433X11518401E8`, firmware 5.17.1.0.4. The verified stock driver and firmware-matched RX/TX helpers remained unchanged throughout these tests.

### Receive baseline

`artifacts/hardware/run.lvt3ty.VQOaoF/report.log` records a complete 120-second native receive session without an Apple transfer. It exited normally after `lab_stop_requested`, reported 4,877 accepted helper writes with no TX errors, and left no PaperDrop radio resources or recovery requirement.

### Initial Apple transfer and diagnosis

- `artifacts/hardware/run.AElipo.pH46he/report.log`: a Mac discovered PaperDrop, its request was accepted, and upload began. Publication failed with `invalid input parameter`; no file was published. Final radio cleanup was successful. The sender result is preserved at `artifacts/hardware/milestone-2b/airdrop-sender-result.png`.
- `artifacts/hardware/run.OsWqdt.H1NfSt/report.log`: stage-specific diagnostics localized the failure to `publish: Invalid argument (os error 22)`. Kindle user storage rejected the atomic `RENAME_NOREPLACE` operation with `EINVAL`.
- `src/storage.rs` now retries only that error with a destination collision check followed by plain rename. Other rename errors remain unchanged. Tests cover successful fallback publication and preservation of an existing destination file.

Host and Linux validation passed before the final attempt: Owly 80 tests, PaperDrop 10, integration 7, and radio 17 on macOS / 24 on Linux. Strict Clippy and the static ARMv7 ELF build also passed. The tested application SHA-256 was `c91a5aa777de471749290c90e1b1c6df487f40ea3e997fc09c0edfe04203b3b6`.

### Successful Apple AirDrop

`artifacts/hardware/run.yvELAs.4dRu9r/report.log` records a real Mac AirDrop request, upload, and `received` event with one file. The run exited 0. The downloaded `/documents/paperdrop-airdrop-fixture.txt` is 165 bytes and matches the source fixture exactly:

`11fbc3434a6ec8df077ac035bffe2492e33445ac17fd854339168d435b7a4670`

The received copy is preserved beside the report. The final doctor reports both helpers absent, `paperdrop0` and `radiotap0` absent, no session lock, and `recovery_required:false`. This satisfies the native Apple AirDrop file-integrity and radio-resource cleanup acceptance criteria.

### EPUB and on-device readability checks

`artifacts/hardware/run.lFGqCi.kHoVyb/report.log` records a successful 1,559-byte EPUB AirDrop followed by two attempts to send the same name again. The first transfer published one file; the repeats failed at `create` with `entity already exists`, confirming that existing documents are not overwritten. The received EPUB is preserved beside the report and matches `artifacts/hardware/milestone-2b/paperdrop-airdrop-fixture.epub` exactly, with SHA-256 `373ae3ba8ad387be92290e6a57912d6428396282c6147feb02be6f61af7ebe05`. The run exited 0 and final radio cleanup was clean.

The directly sideloaded EPUB did not appear in the PW6 local library, so EPUB is not claimed as a verified readable format. The previously transferred `paperdrop-airdrop-fixture.txt` was opened on the device and its contents were verified by the user, completing the native-document readability check.
