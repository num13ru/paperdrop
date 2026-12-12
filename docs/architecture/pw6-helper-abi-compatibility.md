# PW6 helper ABI compatibility

The saved 5.17.1.0.4 `wlan_drv_gen4m.ko` and both published KODrop 5.18.1 helpers were checked against their recorded SHA-256 digests. Both helpers are little-endian ARM ELF32 relocatable objects. Both report `5.15.41-lab126 SMP preempt mod_unload modversions ARMv7 p2v8` and `license=GPL`. Their source uses GPL-2.0-only. Neither has a runtime result on 5.17.1.0.4. [Stock module identity](../milestones/milestone-2-stock-radio.md) · [KODrop module checksums](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/bin/SHA256SUMS)

## Required imports

The table covers the union of undefined ELF symbols and `__versions` entries. The kernel checks `module_layout` even though it has no undefined symbol entry. **Version matches** and **Version mismatch** compare CRCs recorded in the artifacts. A dash in the stock-driver column means the driver provides no version evidence for that name. The stock-driver table records imports, so export type, namespace and configuration for prospective helpers still require a matching kernel export table. The `init_net` mismatch independently excludes use of the published helpers on the target.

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
| `__pv_phys_pfn_offset` | `0x987c11c7` | — | — | Needs target evidence |
| `__stack_chk_fail` | `0x3ea1b6e4` | `0x3ea1b6e4` | `0x3ea1b6e4` | Version matches |
| `__stack_chk_guard` | `0x8f678b07` | `0x8f678b07` | `0x8f678b07` | Version matches |
| `__wake_up` | `0x3dcf1ffa` | — | `0x3dcf1ffa` | Version matches |
| `_printk` | `0x92997ed8` | `0x92997ed8` | `0x92997ed8` | Version matches |
| `_raw_spin_lock_irqsave` | `0xde55e795` | — | `0xde55e795` | Version matches |
| `_raw_spin_trylock` | `0x4dce47d8` | — | — | Needs target evidence |
| `_raw_spin_unlock_irqrestore` | `0xf3d0b495` | — | `0xf3d0b495` | Version matches |
| `add_wait_queue` | `0xa17bd3fc` | — | — | Needs target evidence |
| `arm_copy_from_user` | `0xae353d77` | `0xae353d77` | `0xae353d77` | Version matches |
| `arm_copy_to_user` | `0x51a910c0` | — | `0x51a910c0` | Version matches |
| `cancel_delayed_work_sync` | `0x939e96d0` | — | `0x939e96d0` | Version matches |
| `capable` | `0xc6cbbc89` | `0xc6cbbc89` | — | Needs target evidence |
| `delayed_work_timer_fn` | `0x253af43d` | — | `0x253af43d` | Version matches |
| `dev_get_by_name` | `0xe251db2a` | `0xe251db2a` | — | Needs target evidence |
| `finish_wait` | `0x49970de8` | — | `0x49970de8` | Version matches |
| `high_memory` | `0x8a7d1c31` | — | — | Needs target evidence |
| `init_net` | `0xa2866cdf` | `0xa2866cdf` | `0xc4f94887` | Version mismatch |
| `init_wait_entry` | `0xfe487975` | — | `0xfe487975` | Version matches |
| `jiffies` | `0x526c3a6c` | `0x526c3a6c` | `0x526c3a6c` | Version matches |
| `jiffies_to_msecs` | `0x37befc70` | `0x37befc70` | `0x37befc70` | Version matches |
| `kfree` | `0x037a0cba` | `0x037a0cba` | `0x037a0cba` | Version matches |
| `kmalloc_caches` | `0x87a67a4f` | — | `0x87a67a4f` | Version matches |
| `kmem_cache_alloc_trace` | `0x9301d108` | — | `0x9301d108` | Version matches |
| `memcmp` | `0x71c90087` | `0x71c90087` | `0x71c90087` | Version matches |
| `memcpy` | `0x9d669763` | `0x9d669763` | `0x9d669763` | Version matches |
| `memdup_user` | — | `0xe2e8065e` | — | Needs target evidence |
| `memset` | `0x5f754e5a` | `0x5f754e5a` | `0x5f754e5a` | Version matches |
| `misc_deregister` | `0x260ec1b1` | `0x260ec1b1` | — | Needs target evidence |
| `misc_register` | `0x721c95fd` | `0x721c95fd` | — | Needs target evidence |
| `mod_delayed_work_on` | `0xc87ab495` | — | — | Needs target evidence |
| `module_layout` | `0xa7a44e3d` | `0xa7a44e3d` | `0xa7a44e3d` | Version matches |
| `module_put` | `0x4c2c7503` | `0x4c2c7503` | — | Needs target evidence |
| `mutex_lock` | — | `0xe35885f1` | `0xe35885f1` | Version matches |
| `mutex_lock_interruptible` | `0x8fe45ec3` | — | — | Needs target evidence |
| `mutex_trylock` | `0x246a4871` | — | — | Needs target evidence |
| `mutex_unlock` | `0x81cdc194` | `0x81cdc194` | `0x81cdc194` | Version matches |
| `no_llseek` | `0x47eb1e08` | `0x47eb1e08` | — | Needs target evidence |
| `param_ops_bool` | `0x4a254f43` | `0x4a254f43` | — | Needs target evidence |
| `param_ops_string` | `0x102ea35c` | `0x102ea35c` | — | Needs target evidence |
| `param_ops_uint` | `0x3e57a963` | `0x3e57a963` | — | Needs target evidence |
| `pfn_valid` | `0x51e77c97` | — | — | Needs target evidence |
| `prepare_to_wait_event` | `0x647af474` | — | `0x647af474` | Version matches |
| `queue_delayed_work_on` | `0x430cdde8` | — | `0x430cdde8` | Version matches |
| `register_netdevice_notifier` | `0xd2da1048` | — | — | Needs target evidence |
| `remove_wait_queue` | `0x983ac031` | — | — | Needs target evidence |
| `rtnl_is_locked` | `0x85670f1d` | — | `0x85670f1d` | Version matches |
| `rtnl_lock` | `0xc7a4fbed` | `0xc7a4fbed` | `0xc7a4fbed` | Version matches |
| `rtnl_unlock` | `0x6e720ff2` | `0x6e720ff2` | `0x6e720ff2` | Version matches |
| `schedule` | `0x01000e51` | — | `0x01000e51` | Version matches |
| `scnprintf` | `0x314b20c8` | `0x314b20c8` | `0x314b20c8` | Version matches |
| `simple_read_from_buffer` | `0x528c709d` | `0x528c709d` | — | Needs target evidence |
| `strcmp` | `0xe2d5255a` | `0xe2d5255a` | `0xe2d5255a` | Version matches |
| `system_wq` | `0x2d3385d3` | — | `0x2d3385d3` | Version matches |
| `try_module_get` | `0x69ab027f` | `0x69ab027f` | — | Needs target evidence |
| `unregister_netdevice_notifier` | `0x9d0d6206` | — | — | Needs target evidence |
| `vmalloc_to_page` | `0x14bdd27a` | — | — | Needs target evidence |
| `warn_slowpath_fmt` | `0x2cfde9a2` | — | `0x2cfde9a2` | Version matches |

## Exact-source export evidence

The checked Amazon archive contains source export declarations for every name marked **Needs target evidence** except `param_ops_uint` in the direct-macro search. That symbol is generated by the parameter-operation macros in `kernel/params.c`. Wait-queue and workqueue code, networking and netdevice notifier code, ARM memory helpers, module references, and the misc-device interface are represented. Source declarations need the exact Kconfig and build output to determine target export ownership and CRCs. The recovered config enables MMU, ARM EABI and unwinding, strict module memory permissions, module unload and modversions. It leaves kprobes, the function tracer, signatures and unused-export trimming disabled. [Kernel build environment](pw6-kernel-build-environment.md)

## Driver-private ABI

Linux module CRCs cover exported kernel interfaces. KODrop additionally assumes a particular stock driver’s layouts, function semantics and probe guards. The 5.17.1.0.4 driver has a different hash and provides no normal export table for those internals. RX still needs exact-target confirmation of the wait-queue ownership and synchronization, queue link/count semantics, descriptor representation, and lifetime under detach. TX still needs exact-target confirmation of the packet allocation/enqueue/completion contracts, descriptor and object layout, channel context, and rate/ACK semantics. A matching symbol name, nearby instructions or matching kernel vermagic alone leaves these gates open. [KODrop RX analysis](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/docs/RX-OBSERVER.md) · [KODrop TX analysis](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/docs/TX-RESEARCH.md)

An offline byte comparison evaluated each compiled-in reference guard against the target stock ELF’s `.text` at the original 5.18.1 offset. Two of 20 RX guards and one of nine direct-TX guards matched. That establishes why the existing offsets and guards cannot be carried across unchanged. These comparisons do not locate equivalent operations or validate any target-specific replacement. [Reference RX guards](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/native/rx_probe/kodrop_rx_probe.c#L153-L178) · [Reference TX guards](https://github.com/hmcneill46/kodrop.koplugin/blob/adf07cb79b44ffb9405a08ed1c97a0d4debb46a6/native/tx_probe/vendor_guards.h)
