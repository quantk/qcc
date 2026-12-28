{
  description = "qcc — control center for coding agents";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/02c087f3fe673c9e317f206a627cb6b910336dbe";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      ...
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f system);
      inherit (nixpkgs) lib;

      # What the packages are built from: the Rust workspace and the desktop app,
      # without docs, site and scripts, so that editing those rebuilds nothing.
      src = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [
          ./Cargo.toml
          ./Cargo.lock
          ./crates
          ./plugins
          ./wit
          ./apps/desktop
        ];
      };
      version = (lib.importTOML ./Cargo.toml).workspace.package.version;
    in
    {
      packages = forAllSystems (
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ rust-overlay.overlays.default ];
          };
          # The toolchain of rust-toolchain.toml: the daemon embeds the bundled
          # plugins, compiled to wasm32-wasip2, which the nixpkgs Rust lacks.
          rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          rustPlatform = pkgs.makeRustPlatform {
            cargo = rust;
            rustc = rust;
          };
          qcc = pkgs.callPackage ./nix/qcc.nix { inherit rustPlatform src version; };
          desktop = pkgs.callPackage ./nix/desktop.nix {
            inherit src version qcc;
            desktopEnv = pkgs.callPackage ./nix/desktop-env.nix { };
          };
        in
        {
          inherit qcc desktop;
          # The desktop app comes with qcc and qccd, so it is everything.
          default = desktop;
        }
      );

      apps = forAllSystems (system: {
        default = {
          type = "app";
          program = lib.getExe self.packages.${system}.desktop;
          meta.description = "The qcc desktop app";
        };
        desktop = self.apps.${system}.default;
        qcc = {
          type = "app";
          program = lib.getExe self.packages.${system}.qcc;
          meta.description = "The qcc CLI";
        };
      });

      overlays.default = final: _prev: {
        qcc = self.packages.${final.stdenv.hostPlatform.system}.qcc;
        qcc-desktop = self.packages.${final.stdenv.hostPlatform.system}.desktop;
      };

      devShells = forAllSystems (
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ rust-overlay.overlays.default ];
          };
          # Toolchain version and targets live in rust-toolchain.toml so that
          # rustup users get the same setup.
          rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

          core = [
            rust
            pkgs.pkg-config
            pkgs.sqlite
            pkgs.wasm-tools
            pkgs.git
            pkgs.gnumake
            # For the speech engine of crates/qcc-speech, which is C++.
            pkgs.cmake
          ];
          # The engine is several times slower without the processor's own instructions. Nix
          # leaves them out twice: in the compiler wrapper, and through SOURCE_DATE_EPOCH, by
          # which ggml takes the build for one that must run anywhere.
          speech = {
            NIX_ENFORCE_NO_NATIVE = "0";
            TRANSCRIBE_CMAKE_ARGS = "-DGGML_NATIVE=ON";
          };

          desktopEnv = pkgs.callPackage ./nix/desktop-env.nix {
            electronDist = pkgs.electron.dist;
          };
        in
        {
          # The website in site/: Node and pnpm, nothing of Rust. `nix develop .#site`.
          site = pkgs.mkShell {
            packages = [
              pkgs.nodejs
              pkgs.pnpm
            ];
          };

          # The daemon, the CLI and the plugins. No GUI dependencies.
          default = pkgs.mkShell (speech // { packages = core; });

          # The desktop app on top of that: Node for its build, and Electron.
          # `nix develop .#desktop`.
          desktop = pkgs.mkShell (speech // {
            packages = core ++ [
              pkgs.nodejs
              pkgs.pnpm
              pkgs.electron
            ];
            # For `./dev`: Electron's files, to put the app together from, and what they
            # need around them.
            QCC_ELECTRON_DIST = pkgs.electron.dist;
            QCC_DESKTOP_ENV = desktopEnv;
          });
        }
      );
    };
}
