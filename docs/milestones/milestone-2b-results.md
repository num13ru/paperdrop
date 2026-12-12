# Milestone 2B results

**BLOCKED_BY_KERNEL_ABI** as of 2026-12-12. The exact Kindle config and matching ARM compiler are available. Amazon’s 5.17.1.0.4 kernel source cannot complete `olddefconfig` because it references an omitted `drivers/misc/mediatek/cfa/Kconfig`. The actual Kindle configuration enables `CONFIG_MTK_CFA=m`. The build produced a working Kconfig host tool and stopped before the generated headers and `Module.symvers` needed by external modules. [Kernel build environment](../architecture/pw6-kernel-build-environment.md)

| Phase | Result |
| --- | --- |
| 2B.1, reference audit | Pinned KODrop source, binaries, runtime and Owly integration reviewed. The port plan keeps PaperDrop’s existing Owly version and receiver/storage adapter. |
| 2B.2, toolchain and exact config | Recovered the full 5,656-line config from the earlier PW6 Probe inventory through MTP. Verified the source archive, Arm GNU Toolchain 11.3.Rel1 checksum, GCC and linker. Reproduced the source blocker in the Linux Nix shell. |
| 2B.3, ABI comparison | Audited all 63 symbol requirements. The stock driver provides version evidence for 39, including the `init_net` mismatch with both KODrop modules. Another 24 need exact-target evidence. The reference private-driver guards also differ at most original offsets. |
| 2B.4–2B.9, port and integration | Pending exact kernel exports, generated headers and verified driver layouts. No helper build or backend is ready for use. |
| 2B.10, preflight | Read-only MTP retrieval and extension listing completed. There is no firmware-matched payload to install or test. |
| 2B.11–2B.12, hardware and AirDrop | Pending the earlier gates and separate operator approvals. |

[Reference architecture](../architecture/kodrop-port-analysis.md) · [Complete helper ABI comparison](../architecture/pw6-helper-abi-compatibility.md) · [Preflight](milestone-2b-preflight.md)

## Verification

The pinned KODrop offline lease and resource-limit suite passed five tests. PaperDrop formatting, Clippy, shell lint, Python syntax, nine host tests and the ARMv7 userspace build and ELF check passed in the pinned shell. The ABI comparison ran against the three saved ELF files and rejected an incorrect hash, a malformed export table, and a partial table with a mismatched CRC. MTP retrieved the existing inventory and listed the existing extensions. Firmware-matched helper compilation, loading, active radio work, live Wi-Fi restoration and native AirDrop remain unverified.
