# PW6 5.17.1.0.4 native profile

## Identity and build evidence

| Item | Value |
| --- | --- |
| Device / firmware | Kindle Paperwhite 12th generation / `5.17.1.0.4` |
| Kernel | `5.15.41-lab126` |
| Stock wireless driver SHA-256 | `bf1fac240009ac90057377642331791079f07dee0ef48844bdae5766cb9044eb` |
| Target config SHA-256 | `c58b82b58c8bdc9d49c6fa6a0f7fdc8ec3acb0e2e5dc4dd7fe251ced2be743aa` |
| Required-symbol `Module.symvers` SHA-256 | `a619f317b100523cdd4fe0d947c1c7e493b97ce5d8b1eacfb18e9226b57e295e` |
| RX helper SHA-256 | `ab4ce79ee6d5a000dbe4098a6064eeb6a66f594cc6aac2caf6121373856cbc5c` |
| TX helper SHA-256 | `1004b520cef8884503bf855f832724821df06cb40b02ca9fe65ea7f11fa193c3` |

The 63 required kernel symbol records were recovered from the saved stock kernel image. The build uses the checksum-verified target configuration, Arm GNU Toolchain 11.3.Rel1, generated external-module headers and only the required export records. The omitted CFA Kconfig is satisfied by the reviewed tristate declaration in this directory; no kernel image or complete kernel module set is built. See `artifacts/hardware/milestone-2b/reproducible-native-build.log`.

Both helpers are ARM ELF32 relocatable modules for the target release. `scripts/build-native.sh` builds them and runs their offline ELF, symbol-version and driver-guard verification. The retained files are under `artifacts/hardware/milestone-2b/target-build/`. These are offline compatibility results, not proof that loading or packet I/O works on the device.

## Runtime guards and limits

- The native session is disabled by default, requires root and an explicit 1–300 second receive window, and rejects a different kernel, driver hash, helper hash, active PaperDrop radio resource or existing recovery marker.
- RX attachment and direct TX depend on exact-target instruction guards and validated private driver state. The TX function address is obtained from the running exact driver's `kallsyms` entry. No compatibility check is bypassed and no module is force-loaded.
- RX/TX operation is opt-in, with finite capture/transmit deadlines, inspection/frame budgets and TX rate limits. Renewal is disabled for the staged session.
- Channel 44 / 5220 MHz uses bounded nl80211 remain-on-channel requests with dynamic family/group discovery, ACK, cookie, READY and EXPIRED validation.
- The session snapshots LIPC power/Wi-Fi state, pauses only the exact `wifid` PID/start-time pair, owns a nonpersistent `paperdrop0` TUN, serializes recovery and starts an independent same-binary watchdog before radio takeover.
- Normal cleanup stops the channel and transport before removing helpers and restoring Wi-Fi/power state. Channel or transport failures propagate to the caller. If local cleanup cannot finish, the watchdog is retained and `/mnt/us/paperdrop/recovery.required` is written.

These paths have unit and integration coverage, but no fault-injected or on-device recovery validation. A kernel/driver hang can still prevent userspace recovery. Installation through MTP does not load either module. Loading modules, changing monitor/ROC state, transmitting frames and attempting a real AirDrop transfer each require the approved staged hardware test.
