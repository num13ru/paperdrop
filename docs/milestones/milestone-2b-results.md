# Milestone 2B results

**Offline implementation complete; explicit hardware approval required.** The kernel-ABI build blocker is resolved, both firmware-matched helpers build, and the KODrop-derived backend is integrated. Milestone 2B is **not complete**: no native radio code has executed on the PW6 and no Apple AirDrop transfer has been attempted.

| Phase | Result |
| --- | --- |
| 2B.1, reference audit | Pinned KODrop `adf07cb79b44ffb9405a08ed1c97a0d4debb46a6`. Retained PaperDrop's Owly `b611c3024924cf9fa20a048dfeaaafd3ce1e39c2`; KODrop used `9a676e11d011c34ea32798a2541f2b1eeb66e731`. Provenance and licensing limits are recorded. |
| 2B.2, minimal ABI environment | Recovered the exact target config and used Arm GNU Toolchain 11.3.Rel1. Added only the omitted CFA tristate declaration, generated external-module headers, and recovered the 63 required symbol-version records from the stock kernel image. No complete kernel build is required. |
| 2B.3, target driver adaptation | Adapted RX/TX private interfaces and exact instruction guards for stock driver SHA-256 `bf1fac240009ac90057377642331791079f07dee0ef48844bdae5766cb9044eb`. Offline verification passes; runtime semantics remain subject to the staged device test. |
| 2B.4, helper artifacts | Built RX `ab4ce79ee6d5a000dbe4098a6064eeb6a66f594cc6aac2caf6121373856cbc5c` and TX `1004b520cef8884503bf855f832724821df06cb40b02ca9fe65ea7f11fa193c3`. Both retained under `artifacts/hardware/milestone-2b/target-build/`. |
| 2B.5–2B.9, port and offline integration | Added the Rust radio crate, native nl80211 ROC, temporary TUN, timed session/watchdog recovery, bounded KODrop transport, scoped mDNS/TCP/TLS receiver, safe PaperDrop storage, KUAL receive action and guarded MTP deployment. Native radio remains disabled by default. |
| 2B.10, preflight and package | The deployment script verifies the static ARMv7 ELF and both helper hashes before installing files. It does not load modules or change radio state. No installation was performed in this run. |
| 2B.11–2B.12, hardware and AirDrop | Not executed. Module loading, monitor/ROC behavior, AWDL RX/TX, peer discovery, real Apple transfer, file integrity on the destination, failure recovery and normal Wi-Fi restoration all remain unverified. |

## Verification

- Reproducible Linux helper/ABI build passed; log: `artifacts/hardware/milestone-2b/reproducible-native-build.log`.
- macOS formatting, Clippy with warnings denied and locked workspace tests passed: Owly 80, PaperDrop library 7, integration 7, radio 17.
- Linux Clippy with warnings denied and locked workspace tests passed: Owly 80, PaperDrop library 7, integration 7, radio 23. The tests include a real local TCP/TLS upload through PaperDrop storage and Linux-only channel/session/TUN parsing tests; they do not exercise PW6 hardware.
- ShellCheck passed for deployment and extension scripts. Five native Python lease/limit tests and two JSON parse checks passed.
- The locked ARMv7 release built as a statically linked little-endian ARM executable with ARM v7 and AAPCS VFP attributes and no interpreter or dynamic dependency. `scripts/check-elf.sh` passed. Combined validation log: `artifacts/hardware/milestone-2b/native-radio-validation.log`.
- Recovery serialization, last-descriptor TUN removal and failure-marker behavior were reviewed and hardened, but not fault-injected or executed on the device.

Next approval boundary: one staged 120-second native receive test on the designated PW6, with separate capture of module/monitor/ROC startup, transport activity, cleanup and Wi-Fi restoration before attempting an Apple AirDrop transfer. Any recovery marker blocks further sessions until reviewed.

[Target profile](../../native/pw6-5.17.1.0.4/profile.md) · [Native provenance](../../native/UPSTREAM.md) · [Kernel build environment](../architecture/pw6-kernel-build-environment.md) · [Helper ABI comparison](../architecture/pw6-helper-abi-compatibility.md)
