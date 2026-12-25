# The desktop app. Its bin/ also links `qcc` and `qccd`: the app starts the
# qccd next to its own binary, and qccd hands agents the qcc next to itself.
# The frontend is also kept in share/qcc/web for remote access, which this
# package's qccd serves to browsers.
{
  lib,
  rustPlatform,
  cargo-tauri-hook,
  fetchPnpmDeps,
  pnpmConfigHook,
  pnpm,
  nodejs,
  pkg-config,
  wrapGAppsHook3,
  makeShellWrapper,
  webkitgtk_4_1,
  gtk3,
  libsoup_3,
  glib-networking,
  librsvg,
  openssl,
  gst_all_1,
  qcc,
  src,
  version,
}:
rustPlatform.buildRustPackage (finalAttrs: {
  pname = "qcc-desktop";
  inherit version src;

  cargoLock.lockFile = ../Cargo.lock;
  buildAndTestSubdir = "apps/desktop/src-tauri";

  pnpmRoot = "apps/desktop";
  pnpmDeps = fetchPnpmDeps {
    inherit (finalAttrs) pname version;
    inherit pnpm;
    # Only what the dependencies are resolved from, so that the hash changes
    # with the lockfile and nothing else.
    src = lib.fileset.toSource {
      root = ../apps/desktop;
      fileset = lib.fileset.unions [
        ../apps/desktop/package.json
        ../apps/desktop/pnpm-lock.yaml
        ../apps/desktop/pnpm-workspace.yaml
      ];
    };
    fetcherVersion = 4;
    # Changes with apps/desktop/pnpm-lock.yaml; see "Nix packages" in docs/development.md.
    hash = "sha256-LrmWPr8yVrPDXEP3ikwQ571NUomCjgQYr7+jvyRjvdk=";
  };

  nativeBuildInputs = [
    cargo-tauri-hook
    nodejs
    pnpm
    pnpmConfigHook
    pkg-config
    wrapGAppsHook3
    makeShellWrapper
  ];

  buildInputs = [
    webkitgtk_4_1
    gtk3
    libsoup_3
    glib-networking
    librsvg
    openssl
    # Voice input: WebKitGTK records the microphone and encodes (MediaRecorder) through
    # GStreamer, and finds no device at all without these. wrapGAppsHook3 puts them on
    # GST_PLUGIN_SYSTEM_PATH_1_0. base: appsink, encodebin, opus; good: pulsesrc (PipeWire
    # serves it too), webm and mp4 muxers; bad: uritranscodebin, which MediaRecorder runs.
    gst_all_1.gstreamer
    gst_all_1.gst-plugins-base
    gst_all_1.gst-plugins-good
    gst_all_1.gst-plugins-bad
  ];

  doCheck = false;

  postInstall = ''
    ln -s ${qcc}/bin/qcc $out/bin/
    makeShellWrapper ${qcc}/bin/qccd $out/bin/qccd --set-default QCC_WEB_DIR $out/share/qcc/web
    mkdir -p $out/share/qcc
    cp -r "$NIX_BUILD_TOP/$sourceRoot/apps/desktop/dist" $out/share/qcc/web
    desktop=$out/share/applications/qcc.desktop
    substituteInPlace $desktop --replace-fail "Exec=qcc-desktop" "Exec=$out/bin/qcc-desktop"
    grep -q '^StartupWMClass=' $desktop || echo 'StartupWMClass=qcc-desktop' >> $desktop
  '';

  meta = {
    description = "Control center for coding agents: the desktop app";
    homepage = "https://github.com/quantk/qcc";
    license = lib.licenses.mit;
    mainProgram = "qcc-desktop";
    platforms = lib.platforms.linux;
  };
})
