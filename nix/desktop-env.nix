# What Electron from nixpkgs needs around it, for a launcher to source. A reference to it
# keeps all of it, Electron included, from the garbage collector.
#
# Only what the user has not set is set, and its name goes to QCC_LAUNCHER_SET: the app
# takes those out of the environment of the daemon, which agents inherit
# (apps/desktop/electron/env.cts).
{
  lib,
  writeTextDir,
  electron,
  gsettings-desktop-schemas,
  gtk3,
  librsvg,
}:
let
  schemas = package: "${package}/share/gsettings-schemas/${package.name}/glib-2.0/schemas";
in
writeTextDir "env.sh" ''
  # Electron: ${electron.dist}
  qcc_set() {
    if [ -z "''${!1:-}" ]; then
      export "$1=$2"
      QCC_LAUNCHER_SET="''${QCC_LAUNCHER_SET:+$QCC_LAUNCHER_SET }$1"
    fi
  }
  # GTK's file dialog ends the program without the first.
  qcc_set GSETTINGS_SCHEMA_DIR ${
    lib.concatMapStringsSep ":" schemas [
      gtk3
      gsettings-desktop-schemas
    ]
  }
  qcc_set GDK_PIXBUF_MODULE_FILE ${librsvg}/lib/gdk-pixbuf-2.0/2.10.0/loaders.cache
  # Never run: it would need root's permissions, and NixOS allows user namespaces, which
  # Chromium prefers. But without its path Chromium does not start.
  qcc_set CHROME_DEVEL_SANDBOX ${electron}/libexec/electron/chrome-sandbox
  export QCC_LAUNCHER_SET
''
