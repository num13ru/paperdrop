# Owly AirDrop source

This snapshot contains `crates/owly-airdrop/src`, its manifest and README, and Owly's MIT license. It comes from Owly 0.5.0 at [`b611c3024924cf9fa20a048dfeaaafd3ce1e39c2`](https://github.com/t4t5/owly/tree/b611c3024924cf9fa20a048dfeaaafd3ce1e39c2). The manifest is standalone. Run the upstream integration tests with their fixtures in an Owly checkout at that revision.

The source change is limited to `src/driver/staging.rs`. On Linux, `rustix::fs::renameat_with(NOREPLACE)` takes the place of the glibc-only `nix::fcntl::renameat2` wrapper. Both call the kernel with `RENAME_NOREPLACE`. Remove this snapshot when the pinned upstream supports Linux musl with the same publication semantics.
