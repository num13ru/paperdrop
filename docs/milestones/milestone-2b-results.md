# Milestone 2B results

**Bounded native reception verified on the target PW6.** The kernel-ABI build blocker was resolved, both firmware-matched helpers were built, and the KODrop-derived backend was integrated and exercised through KUAL. TXT and EPUB AirDrop transfers and existing-name collision behavior were subsequently verified. The separate Milestone 3 graphical application remains subject to its own hardware acceptance.

| Phase | Result |
| --- | --- |
| 2B.1, reference audit | Pinned KODrop `adf07cb79b44ffb9405a08ed1c97a0d4debb46a6`. Retained PaperDrop's Owly `b611c3024924cf9fa20a048dfeaaafd3ce1e39c2`; KODrop used `9a676e11d011c34ea32798a2541f2b1eeb66e731`. Provenance and licensing limits are recorded. |
| 2B.2, minimal ABI environment | Recovered the exact target config and used Arm GNU Toolchain 11.3.Rel1. Added only the omitted CFA tristate declaration, generated external-module headers, and recovered the 63 required symbol-version records from the stock kernel image. No complete kernel build is required. |
| 2B.3, target driver adaptation | Adapted RX/TX private interfaces and exact instruction guards for stock driver SHA-256 `bf1fac240009ac90057377642331791079f07dee0ef48844bdae5766cb9044eb`. Offline verification and the bounded target receive path passed; other drivers and firmware remain unsupported. |
| 2B.4, helper artifacts | Built RX `ab4ce79ee6d5a000dbe4098a6064eeb6a66f594cc6aac2caf6121373856cbc5c` and TX `1004b520cef8884503bf855f832724821df06cb40b02ca9fe65ea7f11fa193c3`. Both retained under `artifacts/hardware/milestone-2b/target-build/` and loaded during approved device sessions. |
| 2B.5–2B.9, port and offline integration | Added the Rust radio crate, native nl80211 ROC, temporary TUN, timed session/watchdog recovery, bounded KODrop transport, scoped mDNS/TCP/TLS receiver, safe PaperDrop storage, KUAL receive action and guarded MTP deployment. Native radio remains disabled by default. |
| 2B.10, preflight and package | The deployment script verified the static ARMv7 ELF and both helper hashes before installation. Approved MTP installation and KUAL execution subsequently completed; installation itself did not load modules or change radio state. |
| 2B.11–2B.12, hardware and AirDrop | Bounded native reception passed on the target PW6. Module/monitor/ROC startup, AWDL peer discovery, real TXT and EPUB transfers, existing-name refusal, content integrity and post-session cleanup were exercised. Broader fault injection and non-target compatibility remain unverified. |

## Verification

- Reproducible Linux helper/ABI build passed; log: `artifacts/hardware/milestone-2b/reproducible-native-build.log`.
- macOS formatting, Clippy with warnings denied and locked workspace tests passed: Owly 80, PaperDrop library 7, integration 7, radio 17.
- Linux Clippy with warnings denied and locked workspace tests passed: Owly 80, PaperDrop library 7, integration 7, radio 23. The tests include a real local TCP/TLS upload through PaperDrop storage and Linux-only channel/session/TUN parsing tests; they do not exercise PW6 hardware.
- ShellCheck passed for deployment and extension scripts. Five native Python lease/limit tests and two JSON parse checks passed.
- The locked ARMv7 release built as a statically linked little-endian ARM executable with ARM v7 and AAPCS VFP attributes and no interpreter or dynamic dependency. `scripts/check-elf.sh` passed. Combined validation log: `artifacts/hardware/milestone-2b/native-radio-validation.log`.
- Recovery serialization, last-descriptor TUN removal and failure-marker behavior were reviewed and hardened. Normal post-session cleanup was observed on the device; recovery-fault injection was not performed.

## Target hardware evidence

- `artifacts/hardware/run.yvELAs.4dRu9r/report.log` records a discovered peer, accepted AirDrop request, completed TXT upload and clean final doctor state. The received `paperdrop-airdrop-fixture.txt` SHA-256 was verified as `11fbc3434a6ec8df077ac035bffe2492e33445ac17fd854339168d435b7a4670`.
- `artifacts/hardware/run.lFGqCi.kHoVyb/report.log` records a completed EPUB upload followed by two refused existing-name transfers with zero files published. The EPUB SHA-256 was `373ae3ba8ad387be92290e6a57912d6428396282c6147feb02be6f61af7ebe05`.
- Both reports end without a PaperDrop TUN, radio-session lock, loaded helper or recovery marker. The exercised target path and normal Wi-Fi restoration passed; these results do not establish compatibility with other Kindle models, firmware, drivers or Apple devices.

Milestone 2B is complete for the bounded target workflow. The standalone graphical application is tracked separately in [Milestone 3 status](milestone-3-native-application.md) and requires its own hardware approval and acceptance. Any recovery marker continues to block new native sessions until reviewed.

[Target profile](../../native/pw6-5.17.1.0.4/profile.md) · [Native provenance](../../native/UPSTREAM.md) · [Kernel build environment](../architecture/pw6-kernel-build-environment.md) · [Helper ABI comparison](../architecture/pw6-helper-abi-compatibility.md)
