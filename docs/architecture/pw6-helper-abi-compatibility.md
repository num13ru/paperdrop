# PW6 helper ABI compatibility

The saved 5.17.1.0.4 `wlan_drv_gen4m.ko` and both published KODrop 5.18.1 helpers were checked against their recorded SHA-256 digests. Both helpers are little-endian ARM ELF32 relocatable objects. Both report `5.15.41-lab126 SMP preempt mod_unload modversions ARMv7 p2v8` and `license=GPL`. Their source uses GPL-2.0-only. Neither has a runtime result on 5.17.1.0.4. [Stock module identity](../milestones/milestone-2-stock-radio.md) · [KODrop module checksums](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/bin/SHA256SUMS)

## Required imports

The table covers the union of undefined ELF symbols and `__versions` entries in the published 5.18.1 reference helpers. The kernel checks `module_layout` even though it has no undefined symbol entry. **Version matches** compares CRCs recorded in the reference and stock-driver artifacts. A dash in the stock-driver column means the driver provides no version evidence for that name. All 63 requirements have now been recovered from the saved stock kernel image; **Recovered from kernel image** marks the 24 not represented by stock-driver imports. The original `init_net` mismatch independently excludes the published helpers, while the rebuilt target helpers carry the recovered target CRC.

```sh
nix develop -c python3 scripts/audit-helper-abi.py "$stock_driver" "$kodrop_checkout/bin"
```

| Symbol | RX reference | TX reference | Target stock driver | Status |
| --- | --- | --- | --- | --- |
| `__aeabi_uidivmod` | — | `0xf7802486` | `0xf7802486` | Version matches |
| `__aeabi_unwind_cpp_pr0` | `0xefd6cf06` | `0xefd6cf06` | `0xefd6cf06` | Version matches |
| `__aeabi_unwind_cpp_pr1` | `0x2e5810c6` | `0x2e5810c6` | `0x2e5810c6` | Version matches |
| `__check_object_size` | `0x88db9f48` | — | `0x88db9f48` | Version matches |
| `__msecs_to_jiffies` | `0x7f02188f` | `0x7f02188f` | `0x7f02188f` | Version matches |
| `__pv_phys_pfn_offset` | `0x987c11c7` | — | — | Recovered from kernel image |
| `__stack_chk_fail` | `0x3ea1b6e4` | `0x3ea1b6e4` | `0x3ea1b6e4` | Version matches |
| `__stack_chk_guard` | `0x8f678b07` | `0x8f678b07` | `0x8f678b07` | Version matches |
| `__wake_up` | `0x3dcf1ffa` | — | `0x3dcf1ffa` | Version matches |
| `_printk` | `0x92997ed8` | `0x92997ed8` | `0x92997ed8` | Version matches |
| `_raw_spin_lock_irqsave` | `0xde55e795` | — | `0xde55e795` | Version matches |
| `_raw_spin_trylock` | `0x4dce47d8` | — | — | Recovered from kernel image |
| `_raw_spin_unlock_irqrestore` | `0xf3d0b495` | — | `0xf3d0b495` | Version matches |
| `add_wait_queue` | `0xa17bd3fc` | — | — | Recovered from kernel image |
| `arm_copy_from_user` | `0xae353d77` | `0xae353d77` | `0xae353d77` | Version matches |
| `arm_copy_to_user` | `0x51a910c0` | — | `0x51a910c0` | Version matches |
| `cancel_delayed_work_sync` | `0x939e96d0` | — | `0x939e96d0` | Version matches |
| `capable` | `0xc6cbbc89` | `0xc6cbbc89` | — | Recovered from kernel image |
| `delayed_work_timer_fn` | `0x253af43d` | — | `0x253af43d` | Version matches |
| `dev_get_by_name` | `0xe251db2a` | `0xe251db2a` | — | Recovered from kernel image |
| `finish_wait` | `0x49970de8` | — | `0x49970de8` | Version matches |
| `high_memory` | `0x8a7d1c31` | — | — | Recovered from kernel image |
| `init_net` | `0xa2866cdf` | `0xa2866cdf` | `0xc4f94887` | Reference mismatch; target CRC recovered |
| `init_wait_entry` | `0xfe487975` | — | `0xfe487975` | Version matches |
| `jiffies` | `0x526c3a6c` | `0x526c3a6c` | `0x526c3a6c` | Version matches |
| `jiffies_to_msecs` | `0x37befc70` | `0x37befc70` | `0x37befc70` | Version matches |
| `kfree` | `0x037a0cba` | `0x037a0cba` | `0x037a0cba` | Version matches |
| `kmalloc_caches` | `0x87a67a4f` | — | `0x87a67a4f` | Version matches |
| `kmem_cache_alloc_trace` | `0x9301d108` | — | `0x9301d108` | Version matches |
| `memcmp` | `0x71c90087` | `0x71c90087` | `0x71c90087` | Version matches |
| `memcpy` | `0x9d669763` | `0x9d669763` | `0x9d669763` | Version matches |
| `memdup_user` | — | `0xe2e8065e` | — | Recovered from kernel image |
| `memset` | `0x5f754e5a` | `0x5f754e5a` | `0x5f754e5a` | Version matches |
| `misc_deregister` | `0x260ec1b1` | `0x260ec1b1` | — | Recovered from kernel image |
| `misc_register` | `0x721c95fd` | `0x721c95fd` | — | Recovered from kernel image |
| `mod_delayed_work_on` | `0xc87ab495` | — | — | Recovered from kernel image |
| `module_layout` | `0xa7a44e3d` | `0xa7a44e3d` | `0xa7a44e3d` | Version matches |
| `module_put` | `0x4c2c7503` | `0x4c2c7503` | — | Recovered from kernel image |
| `mutex_lock` | — | `0xe35885f1` | `0xe35885f1` | Version matches |
| `mutex_lock_interruptible` | `0x8fe45ec3` | — | — | Recovered from kernel image |
| `mutex_trylock` | `0x246a4871` | — | — | Recovered from kernel image |
| `mutex_unlock` | `0x81cdc194` | `0x81cdc194` | `0x81cdc194` | Version matches |
| `no_llseek` | `0x47eb1e08` | `0x47eb1e08` | — | Recovered from kernel image |
| `param_ops_bool` | `0x4a254f43` | `0x4a254f43` | — | Recovered from kernel image |
| `param_ops_string` | `0x102ea35c` | `0x102ea35c` | — | Recovered from kernel image |
| `param_ops_uint` | `0x3e57a963` | `0x3e57a963` | — | Recovered from kernel image |
| `pfn_valid` | `0x51e77c97` | — | — | Recovered from kernel image |
| `prepare_to_wait_event` | `0x647af474` | — | `0x647af474` | Version matches |
| `queue_delayed_work_on` | `0x430cdde8` | — | `0x430cdde8` | Version matches |
| `register_netdevice_notifier` | `0xd2da1048` | — | — | Recovered from kernel image |
| `remove_wait_queue` | `0x983ac031` | — | — | Recovered from kernel image |
| `rtnl_is_locked` | `0x85670f1d` | — | `0x85670f1d` | Version matches |
| `rtnl_lock` | `0xc7a4fbed` | `0xc7a4fbed` | `0xc7a4fbed` | Version matches |
| `rtnl_unlock` | `0x6e720ff2` | `0x6e720ff2` | `0x6e720ff2` | Version matches |
| `schedule` | `0x01000e51` | — | `0x01000e51` | Version matches |
| `scnprintf` | `0x314b20c8` | `0x314b20c8` | `0x314b20c8` | Version matches |
| `simple_read_from_buffer` | `0x528c709d` | `0x528c709d` | — | Recovered from kernel image |
| `strcmp` | `0xe2d5255a` | `0xe2d5255a` | `0xe2d5255a` | Version matches |
| `system_wq` | `0x2d3385d3` | — | `0x2d3385d3` | Version matches |
| `try_module_get` | `0x69ab027f` | `0x69ab027f` | — | Recovered from kernel image |
| `unregister_netdevice_notifier` | `0x9d0d6206` | — | — | Recovered from kernel image |
| `vmalloc_to_page` | `0x14bdd27a` | — | — | Recovered from kernel image |
| `warn_slowpath_fmt` | `0x2cfde9a2` | — | `0x2cfde9a2` | Version matches |

## Exact-source export evidence

The checked Amazon archive contains source export declarations for every name originally lacking stock-driver evidence except `param_ops_uint` in the direct-macro search. That symbol is generated by the parameter-operation macros in `kernel/params.c`. The exact kernel image supplied the required 63 symbol records and CRCs, including the target's `init_net` value, and the generated external-module headers came from the unchanged target config. The recovered table SHA-256 is `a619f317b100523cdd4fe0d947c1c7e493b97ce5d8b1eacfb18e9226b57e295e`. Both target helpers built and passed offline symbol-version verification; their hashes are in the [target profile](../../native/pw6-5.17.1.0.4/profile.md). [Kernel build environment](pw6-kernel-build-environment.md)

## Driver-private ABI

Linux module CRCs cover exported kernel interfaces. KODrop additionally assumes a particular stock driver's layouts, function semantics and probe guards. The 5.17.1.0.4 driver has a different hash and provides no normal export table for those internals. The port now carries target-specific RX queue/wait/descriptor handling and TX allocation/enqueue/completion handling, with exact driver hash and instruction guards. Their compiled artifacts pass the offline guard checks. This resolves the build and static compatibility gates, not the runtime gate: actual attachment, queue ownership, packet lifetime, direct-MSDU behavior and detach still require the approved PW6 test. [KODrop RX analysis](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/docs/RX-OBSERVER.md) · [KODrop TX analysis](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/docs/TX-RESEARCH.md)

An offline byte comparison evaluated each compiled-in reference guard against the target stock ELF's `.text` at the original 5.18.1 offset. Two of 20 RX guards and one of nine direct-TX guards matched. That established why the existing offsets and guards could not be carried across unchanged. Target-specific replacements are now compiled into `native/rx-helper/` and `native/tx-helper/` and verified against the saved stock ELF during each helper build. Successful static guards do not establish over-the-air operation. [Reference RX guards](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/native/rx_probe/kodrop_rx_probe.c#L153-L178) · [Reference TX guards](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/native/tx_probe/vendor_guards.h)
