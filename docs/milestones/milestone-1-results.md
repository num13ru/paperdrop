# Milestone 1 results

**INTEGRATION_FOUNDATION_READY** and **RADIO_BLOCKED** as of 2026-12-12. The pinned Owly libraries compile for ARMv7 musl. The read-only build ran on PW6 firmware 5.17.1.0.4 through KUAL, and the report was retrieved through MTP. Native AirDrop remains blocked by unverified radio and scoped networking operations. [Milestone brief](<../PaperDrop MVP — Milestone 1: AWDL & AirDrop Integration Foundation.md>) · [Radio contract](../architecture/radio-contract.md)

## Verified on the Kindle

MTP installed the extension under `/extensions/paperdrop` and verified each uploaded file by reading it back. The tested CLI was 1,653,064 bytes, with SHA-256 `3efe70857e4f6aa45d303b9e8a4ba73f04eaf46f030b650af0e963ef8006d193`. It came from the release-profile ARMv7 test build. The KUAL launcher also checked the SHA-256 before running `--version`, `capabilities`, and `doctor`.

| Check | KUAL report |
| --- | --- |
| Execution | `exit=0`, `paperdrop 0.1.0`, architecture `arm` |
| Target | Expected PW6 model, firmware 5.17.1.0.4, kernel `5.15.41-lab126` and ARM Linux musl build matched |
| Privilege and driver | Effective UID was root. The live WLAN module link and `srcversion` matched. The on-disk module SHA-256 matched `bf1fac240009ac90057377642331791079f07dee0ef48844bdae5766cb9044eb` |
| Kernel interfaces | Packet, netlink and IPv6 proc entries and the `/dev/net/tun` character device were present. These were presence checks |
| Storage and recovery | The configured documents directory was accessible, with 1,703,256,064 bytes free at inspection. No checked recovery marker existed |
| TLS | Ephemeral Owly/rustls server configuration initialized successfully |
| Radio | Capability report said `radio_blocked` with no available production radio operations |

The report was saved locally at `artifacts/hardware/run.zINoLL.O0YEVJ/report.log` with adjacent `status.txt`. Report SHA-256 is `d2749536509f03ceedefa5700d567575d86f15783d2d60564ac7f301529b362e`. **Check capabilities** was physically exercised. The separate **Show status** screen has shell-lint coverage and remains unverified on E-Ink.

## Build and test results

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check`, `nixfmt --check flake.nix`, ShellCheck for build, MTP and KUAL scripts | Passed in the pinned shell |
| `cargo clippy --locked --all-targets -- -D warnings` | Passed |
| `cargo test --locked` | Nine tests passed. Coverage includes real Owly parser events, explicit acceptance and decline, SHA-256 integrity, malformed and oversized archives, collisions, cleanup and in-memory TLS. The low-space check used injected available-space values |
| Host CLI smoke checks | Version, structured output, explicit blocked exit, invalid arguments/configuration and read-only destination check passed |
| `cargo build --locked --release`, `sh scripts/build.sh` | Host and ARMv7 release builds passed. The target verifier confirmed a static, little-endian v7-A hard-float ELF |
| ARMv7 `cargo test --locked --release --no-run` | PaperDrop receiver harness and upstream AWDL driver harness cross-linked. The ARM harnesses were not run |
| Owly `cargo test --locked -p owly-awdl --features driver -p owly-airdrop --features mdns` | 149 upstream tests passed on Apple Silicon. The 27 Linux veth tests were ignored. The in-memory AWDL suite passed peer synchronization, bidirectional data delivery, backpressure and error propagation |

[Build details and ELF metadata](../architecture/armv7-compatibility.md) · [Upstream selection and patch](../architecture/upstream-selection.md)

## Remaining verification

There was no radio activation, native AirDrop interoperability trial, or physical Linux reference adapter test in this milestone. Exact-device no-replace document publication is unverified. Storage supports flat regular files and publishes atomically per file after Owly's archive completion event. Owly can report archive completion at the CPIO trailer while the HTTP body is still draining. A late filesystem error can leave earlier validated files visible and is reported with the published file count. A filesystem that rejects no-replace rename fails closed. [Driver strategies and hardware research backlog](../architecture/driver-strategy.md)
