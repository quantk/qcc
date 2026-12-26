// What the app was started with, for the programs it starts itself. The daemon outlives the
// window and hands its environment to the agents, so nothing of Electron's, of an AppImage's
// or of the launcher's may get there.

/** Names the launcher set because the user had not; see `nix/desktop-env.nix`. */
export const LAUNCHER_SET = "QCC_LAUNCHER_SET";

const OWN = [
  // Chromium and Electron set these for themselves.
  "CHROME_DESKTOP",
  "CHROME_DEVEL_SANDBOX",
  "CHROME_WRAPPER",
  "ELECTRON_RUN_AS_NODE",
  "ELECTRON_NO_ATTACH_CONSOLE",
  "ORIGINAL_XDG_CURRENT_DESKTOP",
  // The Info.plist of Electron on macOS.
  "MallocNanoZone",
  // The AppImage runtime.
  "APPDIR",
  "APPIMAGE",
  "ARGV0",
  "OWD",
  // Ours, which would reach an app an agent starts.
  "QCC_DAEMON_BIN",
  "QCC_DEV_URL",
  "QCC_PROFILE_DIR",
  LAUNCHER_SET,
];

export function outerEnv(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  const outer = { ...env };
  for (const name of env[LAUNCHER_SET]?.split(" ") ?? []) delete outer[name];
  // Electron renames the desktop for Chromium's sake and keeps the real name here.
  if (env.ORIGINAL_XDG_CURRENT_DESKTOP) outer.XDG_CURRENT_DESKTOP = env.ORIGINAL_XDG_CURRENT_DESKTOP;
  for (const name of OWN) delete outer[name];
  return outer;
}
