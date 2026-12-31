# GitHub Actions and draft releases

[PaperDrop CI](../.github/workflows/ci.yml) runs on GitHub-hosted Ubuntu
24.04 x86-64 runners for pull requests, pushes to master, version tags
and manual runs. Use **Actions → PaperDrop → Run workflow** to check a branch.
Download `paperdrop-armv7` from the run for 14 days. This is the executable
alone. GitHub may remove its executable permission during download.

```mermaid
flowchart LR
    A[Checkout] --> B[Linux checks and ARMv7 build]
    B --> C[Executable artifact]
    B -->|Version tag| D[Verify PW6 inputs and package]
    D --> E[Draft release]
    E --> F[Manual device and distribution review]
    F --> G[Publish]
```

## One-time setup

Enable Actions, allow the pinned actions in the workflow and permit the
draft job to use `contents: write`. No personal token is required. Restrict
creation, modification and deletion of `v*` tags to trusted maintainers
with a GitHub ruleset. The tagged commit supplies the workflow code.

The runner cannot access the local hardware directory. After reviewing
redistribution rights and the configuration for sensitive data, create
a **prerelease** in this repository tagged `pw6-5.17.1.0.4-inputs` with
these three assets from `artifacts/hardware/milestone-2b/` under their
original basenames.

- `target-build/rx-helper/kodrop_rx_probe.ko`
- `target-build/tx-helper/kodrop_tx_probe.ko`
- `pw6-5.17.1.0.4.config`

This prerelease and the Actions artifacts are public even while the
application release is a draft. Include the corresponding GPL helper source,
build materials and notices with it. Review the [helper build guide](architecture/pw6-kernel-build-environment.md)
and [provenance](../native/UPSTREAM.md). Never upload the hardware directory,
device inventories or firmware dumps. The workflow downloads only the named
assets and checks their digests against the installer and packager pins.
Missing or mismatched inputs stop the release.

## Rehearse locally

Use a clean checkout containing the packaging files. Run the
[build checks](containerless-kindle-build.md) first. Place the three inputs
in a flat directory and set INPUTS to its absolute path. Choose a new output
directory for each rehearsal.

```sh
nix develop -c bash scripts/package-release.sh v0.1.0 "$INPUTS" target/release-v0.1.0
cd target/release-v0.1.0
shasum -a 256 -c SHA256SUMS
```

The packager reads the built ELF and working copies of tracked source files.
Rebuild after source changes. The source tarball includes the configuration
at its root. External kernel and toolchain inputs are described in the build
guide. Review changes to helper sources against the pinned binaries before tagging.

## Create a draft

1. Match the root Cargo version, Cargo.lock package entry and KUAL
   `config.xml` version. Only `vX.Y.Z` tags are accepted. Wait for green CI
   on the reviewed commit.
2. From that commit, for example, run `git tag -a v0.1.0 -m "PaperDrop v0.1.0"`
   and `git push origin v0.1.0`. Manual workflow runs never create drafts.
3. Check **Releases** for the draft, generated notes, firmware-specific ZIP,
   source tarball, RELEASE-NOTES.md and SHA256SUMS. Check the downloaded
   files with `shasum -a 256 -c SHA256SUMS`. Follow [INSTALL.md](installation.md)
   and complete the [device checklist](release-readiness.md#before-publishing-a-draft)
   before manually publishing. Record the verified digest through a trusted channel.

If inputs were missing, supply the reviewed assets and rerun the failed
jobs. If uploading failed, inspect any partial draft before retrying.
The workflow never overwrites an existing release. Use a new version for
code fixes instead of moving a published tag.
