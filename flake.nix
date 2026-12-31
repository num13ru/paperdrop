{
  description = "PaperDrop development and Kindle ARMv7 release shell";

  outputs =
    { self }:
    let
      # Match the source pins used for the verified PaperDrop Probe build.
      nixpkgs = builtins.fetchTarball {
        url = "https://github.com/NixOS/nixpkgs/archive/b79fb186802610f5363769394ba4a4b921ea15c9.tar.gz";
        sha256 = "sha256-JBEgYBIuOlup7DBbXC6B1liz98eNSgtOKoFGqKryXU4=";
      };
      rustOverlay = builtins.fetchTarball {
        url = "https://github.com/oxalica/rust-overlay/archive/8771c4aba509d6efb8bf376fd8cb657cce52b013.tar.gz";
        sha256 = "sha256-gvke5rg5P9S2TAXdOASCqEPc/OdvPKaHIGoMlbYLJ/E=";
      };
      systems = [
        "aarch64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];
    in
    {
      devShells = builtins.listToAttrs (
        map (
          system:
          let
            pkgs = import nixpkgs {
              inherit system;
              overlays = [ (import rustOverlay) ];
            };
            crossLinux = system != "x86_64-linux";
            linux = import nixpkgs { system = "x86_64-linux"; };
            rust = pkgs.rust-bin.stable."1.97.1".minimal.override {
              extensions = [
                "rustfmt"
                "clippy"
              ];
              targets = [
                "armv7-unknown-linux-musleabihf"
              ]
              ++ pkgs.lib.optional crossLinux "x86_64-unknown-linux-gnu";
            };
          in
          {
            name = system;
            value = {
              default = pkgs.mkShell {
                # Compile native dependencies with host LLVM and Linux headers.
                env = pkgs.lib.optionalAttrs crossLinux {
                  CC_x86_64_unknown_linux_gnu = "${pkgs.llvmPackages.clang-unwrapped}/bin/clang";
                  AR_x86_64_unknown_linux_gnu = "${pkgs.llvmPackages.llvm}/bin/llvm-ar";
                  CFLAGS_x86_64_unknown_linux_gnu = "-nostdlibinc -isystem ${linux.glibc.dev}/include -isystem ${linux.linuxHeaders}/include";
                };
                PAPERDROP_ARM_CC = "${pkgs.llvmPackages.clang-unwrapped}/bin/clang";
                PAPERDROP_ARM_AR = "${pkgs.llvmPackages.llvm}/bin/llvm-ar";
                packages = [
                  rust
                  pkgs.file
                  pkgs.llvmPackages.llvm
                  pkgs.nixfmt
                  pkgs.python3
                  pkgs.shellcheck
                  pkgs.coreutils
                  pkgs.gnutar
                  pkgs.gzip
                  pkgs.zip
                  pkgs.unzip
                  pkgs.yq-go
                ];
              };
            }
            // pkgs.lib.optionalAttrs pkgs.stdenv.isLinux {
              kernel-abi = pkgs.mkShell {
                PAPERDROP_HOST_LIBC = "${pkgs.stdenv.cc.libc}/lib";
                packages = with pkgs; [
                  bc
                  bison
                  cpio
                  elfutils
                  flex
                  gnumake
                  llvmPackages.llvm
                  openssl
                  perl
                  pkg-config
                  python3
                  xz
                ];
              };
            };
          }
        ) systems
      );
    };
}
