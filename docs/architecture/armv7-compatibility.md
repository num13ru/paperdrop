# ARMv7 compatibility

PaperDrop builds on Apple Silicon with Rust 1.97.1 and LLVM 21.1.8 from the pinned Nix shell. The target is `armv7-unknown-linux-musleabihf`. Cargo resolves frozen dependencies from `Cargo.lock`, and the flake pins both Nix sources by revision and content hash. The existing PaperDrop Probe Rust target and `rust-lld` configuration provided the baseline. [Build shell](../../flake.nix) · [Target configuration](../../.cargo/config.toml)

```sh
nix develop path:. -c cargo build --locked --release
nix develop path:. -c sh scripts/build.sh
```

The host build and the target build use both selected Owly libraries, with the AWDL Tokio driver and scoped mDNS features enabled. The deployable application links ring and uses the AirDrop TLS configuration for its read-only doctor check. The host test completes a TLS handshake over an in-memory stream. The ARM build additionally cross-linked PaperDrop's receiver test harness with the filesystem adapter and Tokio TLS. [Receiver integration](../../src/receiver.rs)

| Dependency area | Finding |
| --- | --- |
| Async, net and mDNS | Tokio, mio and socket2 compile on ARMv7 musl. Interface-scoped multicast still needs a working target link. |
| TLS and crypto | rustls, rcgen, p256 and ring compile on ARMv7. ring compiles freestanding ARM C and assembly using unwrapped Clang and LLVM ar. The pinned Rust target supplies the static musl CRT. |
| Linux archive driver | Owly's original Linux `nix::fcntl::renameat2` and `RenameFlags` imports fail on musl because nix exposes them only on Linux GNU libc. The pinned snapshot uses rustix to request the same atomic `RENAME_NOREPLACE` kernel operation. |
| Standard radio stack | `owly-radio` expects Linux packet, nl80211 and TAP interfaces. The desktop daemon/CLI add D-Bus and optional system services. PaperDrop selects the portable protocol crates and does not build that desktop stack. |

The Nix host compiler wrapper initially injected Apple target flags into ring, which failed on the ARM target. The build script selects the pinned unwrapped compiler and explicitly selects `armv7-a` for ring. Cargo still links through `rust-lld`. [Build script](../../scripts/build.sh) · [AirDrop patch](../../vendor/owly-airdrop/UPSTREAM.md)

| Inspection | Release build |
| --- | --- |
| ELF class and endianness | ELF32, little-endian |
| Architecture | ARM v7-A, EABI5 |
| Floating-point ABI | Hard-float, AAPCS VFP arguments, ELF flags `0x5000400` |
| Interpreter | No `PT_INTERP` |
| Dynamic library dependencies | No `DT_NEEDED` entries |
| Size | 1,653,332 bytes for the `cargo build --release` artifact inspected on 2026-12-12 |
| SHA-256 | `a2948c1ffc87b07b7d9bbff5540df3e64975bcdd9ffd7cbf36eaff4588ad511d` for that build |

`scripts/check-elf.sh` checks these architecture and linking requirements before deploy. `cargo test --release --no-run` may also emit a release-profile CLI artifact using the test dependency resolution. The MTP install verifies the specific binary supplied, and the launcher checks its recorded SHA-256. Use `scripts/build.sh` again after cross-testing to select the normal release artifact. Build pins enable repeatable provisioning. Byte-for-byte reproducibility across hosts has not been measured. [Artifact verifier](../../scripts/check-elf.sh) · [Device verification](../milestones/milestone-1-results.md)
