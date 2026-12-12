# PaperDrop development

- State assumptions before editing. Use `apply_patch` for source and documentation edits. Run `git diff --check` and inspect the complete diff.
- Use `nix develop -c` for project tools. In a checkout with untracked files, use `nix develop path:. -c`. Preserve the source pins and Cargo lockfile. Host installs and changes to Nix configuration, profiles, registries, or lock files require approval.
- Use the existing `mtp-rs` and KUAL workflow. Run any `gh` command outside the sandbox so macOS Keychain credentials are available.
- The target is PW6 firmware 5.17.1.0.4 with the stock wireless driver. Keep code and build outputs separate from `paperdrop-probe`. Cite research evidence and review licensing before reusing source.
- Milestone 1 permits read-only hardware checks and installation under Kindle user storage. Active wireless work requires approval. Driver and firmware changes, kernel modules, USBNetwork, and SSH deployment are outside this milestone.
- Report host test, ELF build, device execution, and wireless integration results individually. Describe what was exercised and any remaining blockers.
