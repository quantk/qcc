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
            inherit
              rustPlatform
              src
              version
              qcc
              ;
            cargo-tauri-hook = pkgs.cargo-tauri.hook.override { cargo = rust; };
          };
        in
        {
          inherit qcc desktop;
          # The desktop app links qcc and qccd into its bin/, so it is everything.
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
          ];

          # Everything the Tauri desktop app needs on top of the core shell.
          desktop = [
            pkgs.cargo-tauri
            pkgs.nodejs
            pkgs.pnpm
            pkgs.webkitgtk_4_1
            pkgs.gtk3
            pkgs.libsoup_3
            pkgs.glib
            pkgs.cairo
            pkgs.pango
            pkgs.gdk-pixbuf
            pkgs.atk
            pkgs.librsvg
            pkgs.openssl
            # Voice input records through GStreamer in WebKitGTK: the same plugins as the
            # package (nix/desktop.nix). GStreamer's setup hook puts them on
            # GST_PLUGIN_SYSTEM_PATH_1_0.
            pkgs.gst_all_1.gstreamer
            pkgs.gst_all_1.gst-plugins-base
            pkgs.gst_all_1.gst-plugins-good
            pkgs.gst_all_1.gst-plugins-bad
          ];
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
          default = pkgs.mkShell { packages = core; };

          # The prototype Electron window (apps/desktop/electron). Nothing of Rust: it
          # connects to a daemon that already runs. `nix develop .#electron`.
          electron = pkgs.mkShell {
            packages = [
              pkgs.nodejs
              pkgs.pnpm
              pkgs.electron
            ];
          };

          # The desktop app on top of that, with its GUI libraries:
          # `nix develop .#desktop`.
          desktop = pkgs.mkShell {
            packages = core ++ desktop;
            shellHook = ''
              export XDG_DATA_DIRS="${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk3}/share/gsettings-schemas/${pkgs.gtk3.name}:$XDG_DATA_DIRS"
            '';
          };
        }
      );
    };
}
