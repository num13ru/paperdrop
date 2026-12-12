# PW6 kernel build environment

## Exact inputs

| Input | Evidence |
| --- | --- |
| Device | Paperwhite 12th generation, firmware `5.17.1.0.4`, build `sangria_bellatrix4-435197`, Linux `5.15.41-lab126` |
| Kernel source | `gplrelease/linux-5.15.tar.gz` from `Kindle_src_5.17.1.0.4_4351970007.tar.gz`. The extracted archive SHA-256 is `72c28d5dfe4595d3c73a75b575dffe49c8adcd5aadc48d5209701b7cccf8e11b`. The original bundle SHA-256 is `c9fc8701698a005299a86cf7988c5809afbdae2dc294489dae3ca31d974ba3c6`. |
| Running config | Retrieved the existing `paperdrop-probe/run.ZeoQw3/inventory.raw` over MTP and retained the complete 5,656-line kernel configuration from its successful inventory section. The config artifact SHA-256 is `c58b82b58c8bdc9d49c6fa6a0f7fdc8ec3acb0e2e5dc4dd7fe251ced2be743aa`. The sanitized inventory carries only selected options. |
| Compiler and linker | Both the inventory’s kernel version string and the recovered configuration identify Arm GNU Toolchain `11.3.Rel1`, GCC `11.3.1 20220712` and GNU ld `2.38.20220708`. The Linux ARM64 archive’s published SHA-256 is `6c713c11d018dcecc16161f822517484a13af151480bbb722badd732412eb55e`. |
| ARM and module conventions | ARM EABI, VFP support, SMP preemption, ARM ELF relocations, `CONFIG_MODVERSIONS=y`, unload enabled, strict module memory permissions and module signatures disabled. Use `ARCH=arm` and the kernel’s `arm-none-eabi-` compiler. PaperDrop userspace uses a separate `armv7-unknown-linux-musleabihf` Rust build. |
| Published `Module.symvers` | Neither the outer bundle nor the Linux archive member list contains a release `Module.symvers` or the prepared build directory. Amazon’s archive includes the matching public kernel source. The installed Gen4m implementation is absent. |

[Amazon source bundle](https://s3.amazonaws.com/kindledownloads/Kindle_src_5.17.1.0.4_4351970007.tar.gz) · [Source provenance](https://github.com/num13ru/paperdrop-probe/blob/fc722578ca8f7f6274211a1ba16ff8c87c69cf1a/docs/research/pw6-vendor-source.md) · [Arm release checksum](https://developer.arm.com/-/media/Files/downloads/gnu/11.3.rel1/binrel/arm-gnu-toolchain-11.3.rel1-aarch64-arm-none-eabi.tar.xz.sha256asc)

The host retains the config in `artifacts/hardware/milestone-2b/pw6-5.17.1.0.4.config`. The original target inventory has additional device and network details. Keep it private and retain only the needed kernel config.

## Build and verification

Use the Linux-only Nix `kernel-abi` shell and the checksum-verified Arm GNU toolchain for the Linux host architecture. On the Mac, the available Linux build environment is Docker Desktop on ARM64. The Nix image used for the investigation is `nixos/nix@sha256:bf1d938835ab96312f098fa6c2e9cab367728e0aad0646ee3e02a787c80d8fb8`. Extract the kernel into the Linux filesystem so case-sensitive paths retain their identity. Keep the source, output and helper build directories separate.

```sh
nix develop .#kernel-abi -c bash scripts/build-kernel-abi.sh \
  "$kernel_source" "$target_config" "$arm_toolchain/bin/arm-none-eabi-" \
  "$new_kernel_output" "$stock_kernel_image" "$stock_driver" "$reference_bin"

nix develop .#kernel-abi -c bash scripts/build-native.sh \
  "$kernel_output" "$arm_toolchain/bin/arm-none-eabi-" "$stock_driver" "$new_helper_output"
```

The first script checks the config checksum and compiler identity, supplies only the reviewed CFA Kconfig declaration, runs `olddefconfig`, requires an unchanged config and exact kernel release, then runs `modules_prepare`. It recovers only the 63 required symbol records from the checksummed stock kernel image and writes a minimal `Module.symvers`; it does not build `vmlinux`, a kernel image or the full module set. The second script builds both helpers and verifies their ELF identities, symbol versions and target driver guards. Neither script deploys or loads a module.

The original source attempt failed because the Amazon archive omits `drivers/misc/mediatek/cfa/Kconfig` while the target config has `CONFIG_MTK_CFA=m`. The reviewed `native/pw6-5.17.1.0.4/cfa.Kconfig` tristate shim removes that Kconfig-only blocker without inventing implementation source. The missing file is not treated as evidence about the runtime CFA module.

The completed offline build produced `Module.symvers` SHA-256 `a619f317b100523cdd4fe0d947c1c7e493b97ce5d8b1eacfb18e9226b57e295e` and the two helper hashes recorded in the target profile. The complete reproducible build log is `artifacts/hardware/milestone-2b/reproducible-native-build.log`. The original failed attempt remains in `kernel-build-clean.log` as historical evidence.

For an independent audit without writing an export table:

```sh
nix develop -c python3 scripts/audit-helper-abi.py \
  "$stock_driver" "$reference_bin" --kernel-image "$stock_kernel_image"
```

[Target profile](../../native/pw6-5.17.1.0.4/profile.md) · [Helper compatibility matrix](pw6-helper-abi-compatibility.md) · [Milestone status](../milestones/milestone-2b-results.md)
