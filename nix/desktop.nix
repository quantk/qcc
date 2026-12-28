# The desktop app: the frontend and the main process of apps/desktop, put together with
# Electron from nixpkgs by the same script as the released packages. `qcc` and `qccd` are
# linked next to the app: it starts the qccd beside its own program, and qccd hands agents
# the qcc next to itself. The frontend is also kept in share/qcc/web for remote access,
# which this package's qccd serves to browsers.
{
  lib,
  stdenv,
  fetchPnpmDeps,
  pnpmConfigHook,
  pnpm,
  nodejs,
  makeShellWrapper,
  patchelf,
  runtimeShell,
  electron,
  desktopEnv,
  qcc,
  src,
  version,
}:
stdenv.mkDerivation (finalAttrs: {
  pname = "qcc-desktop";
  inherit version src;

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
    hash = "sha256-OT7wsmTbUQBf53oV6ZZIH4e02A+S5wDtiwUejVWN/cU=";
  };

  nativeBuildInputs = [
    nodejs
    pnpm
    pnpmConfigHook
    makeShellWrapper
    patchelf
  ];

  buildPhase = ''
    runHook preBuild
    cd apps/desktop
    pnpm run build
    pnpm run build:electron
    node electron/build/package.mjs window build --electron ${electron.dist}
    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall
    mkdir -p $out/bin $out/lib $out/share/qcc
    mv build/qcc-desktop $out/lib/qcc-desktop
    cp -r dist $out/share/qcc/web

    ln -s ${qcc}/bin/qcc ${qcc}/bin/qcc-speech $out/bin/
    makeShellWrapper ${qcc}/bin/qccd $out/bin/qccd --set-default QCC_WEB_DIR $out/share/qcc/web
    ln -s $out/bin/qccd $out/bin/qcc $out/lib/qcc-desktop/

    cat > $out/bin/qcc-desktop <<EOF
    #!${runtimeShell}
    . ${desktopEnv}/env.sh
    exec $out/lib/qcc-desktop/qcc-desktop "\$@"
    EOF
    chmod +x $out/bin/qcc-desktop

    install -Dm644 electron/build/qcc.desktop $out/share/applications/qcc.desktop
    substituteInPlace $out/share/applications/qcc.desktop \
      --replace-fail "Exec=qcc-desktop" "Exec=$out/bin/qcc-desktop"
    install -Dm644 electron/icons/32x32.png $out/share/icons/hicolor/32x32/apps/qcc-desktop.png
    install -Dm644 electron/icons/128x128.png $out/share/icons/hicolor/128x128/apps/qcc-desktop.png
    install -Dm644 electron/icons/128x128@2x.png $out/share/icons/hicolor/256x256/apps/qcc-desktop.png
    runHook postInstall
  '';

  # Its libraries are found already; what looks for them must only not take Electron's own
  # from the package it was copied out of.
  dontStrip = true;
  dontPatchELF = true;
  postFixup = ''
    for program in qcc-desktop chrome_crashpad_handler; do
      file=$out/lib/qcc-desktop/$program
      patchelf --set-rpath "$(patchelf --print-rpath "$file" | sed "s#${electron.dist}#$out/lib/qcc-desktop#g")" "$file"
    done
  '';

  meta = {
    description = "Control center for coding agents: the desktop app";
    homepage = "https://github.com/quantk/qcc";
    license = lib.licenses.mit;
    mainProgram = "qcc-desktop";
    platforms = lib.platforms.linux;
  };
})
