# The CLI (`qcc`), the daemon (`qccd`) and the speech engine it runs (`qcc-speech`): what
# install.sh puts in ~/.local/bin.
{
  lib,
  cmake,
  rustPlatform,
  src,
  version,
}:
rustPlatform.buildRustPackage {
  pname = "qcc";
  inherit version src;

  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [
    "-p"
    "qcc-cli"
    "-p"
    "qcc-daemon"
    "-p"
    "qcc-speech"
  ];

  # For the C++ of qcc-speech, whose build script runs it; there is nothing else to configure.
  nativeBuildInputs = [ cmake ];
  dontUseCmakeConfigure = true;

  # The tests run in CI and in scripts/check.sh. Many of them start daemons,
  # agents' fixtures and git repositories, which the build sandbox is not for.
  doCheck = false;

  meta = {
    description = "Control center for coding agents: the CLI and the daemon";
    homepage = "https://github.com/quantk/qcc";
    license = lib.licenses.mit;
    mainProgram = "qcc";
    platforms = lib.platforms.linux;
  };
}
