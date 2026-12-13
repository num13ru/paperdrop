# PaperDrop development

## Build and verify

- Use the pinned native Nix shell for formatting, Clippy, host tests, and the static ARMv7 release. Use `nix develop -c`, or `nix develop path:. -c` when the checkout has untracked files. Follow the [containerless Kindle build guide](docs/containerless-kindle-build.md) for the exact commands and artifact paths.
- Run Linux-only tests in the same Nix shell on a Linux host. On macOS, report them as pending if a Linux host is unavailable. Use containers only when explicitly requested or when following an existing container-specific workflow.
- Use `nix run` or `nix shell` for temporary tools. Prefer adding recurring tools to `flake.nix` and reuse its source pins. If Nix cannot provide a required tool, report the limitation and propose an alternative before proceeding.
- Preserve the source pins and Cargo lockfile. Changes to host packages, runtimes, or CLI tools, changes to Nix profiles, registries, configuration, or lock files, and Nix garbage collection require explicit approval. Install declared project dependencies inside the project environment and follow the same policy with any package manager.
- Keep all KUAL launchers under **PaperDrop** in `kindle-extension/paperdrop/menu.json`. Validate the menu JSON after editing it.

## Source Code Editing

- State assumptions before editing. Verify failure and recovery paths alongside the normal path, and report the conditions under which the result works.
- Use the native `apply_patch` tool for manual source and documentation changes. Use language-aware refactoring tools where appropriate. If a patch fails, inspect the current file and construct a corrected patch.
- Do not use scripts, text replacement, regular expressions, or substring slicing for ordinary structural code edits. Explain the need for scripting before using it for mechanical bulk transformations, generated files, or dedicated migrations. Python is available for tests, benchmarks, data processing, and diagnostics.
- Run `git diff --check`, inspect the complete diff, and run relevant formatting, compilation, linting, and tests. Report any verification you could not perform.
- Run any `gh` command outside the sandbox so macOS Keychain credentials are available.

## Code quality

-  Run [`deslop-please`](https://github.com/deterministic-machines/deslop-please) to check for sloppy code structure.
-  Errors flagged by `deslop-please` must be fixed from first principles, don't do mechanical moves to hide them.
  - `module-cycle` & `tangle`: what is the indented layer of abstraction? Which module should be at which layer?
  - `field-leak` & `shallow-module`: Why we have these fields/functions at all? What are the patterns of use? Can they be hidden behind a narrow interface? Don't fix each leak one at a time, fix them holistically.
  - Draw a diagram to help user understand the before and proposed after structure.

## Kindle deployment

- Target a jailbroken PW6 on firmware 5.17.1.0.4 with KUAL and the stock wireless driver.
- Deploy the verified Nix release with `nix develop -c bash scripts/deploy.sh <action> <Kindle USB location>`. Use `update` for an existing PaperDrop installation, `install` for a fresh one, `rollback` to restore the previous build, and `fetch` to retrieve device reports.
- Let the script handle transfers, checksum verification, and rollback. Fix script defects there before retrying. Report an unavailable device and ask for direction if the target is ambiguous or recovery requires a materially different destructive action.
- Milestone 1 permits read-only hardware checks and installation under Kindle user storage. Active wireless work requires approval. Driver and firmware changes, kernel modules, USBNetwork, and SSH deployment are outside this milestone.
- Report host test, ELF build, device execution, and wireless integration results individually. Record what was exercised and any remaining blockers.
- Keep code and build outputs separate from `paperdrop-probe`. Cite research evidence and review licensing before reusing source.
