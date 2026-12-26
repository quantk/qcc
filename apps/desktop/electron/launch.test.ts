import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { afterEach, beforeEach, expect, it } from "vitest";

import { outerEnv } from "./env.cjs";
import { daemonProgram, defaultDataDir, defaultSocket, launchDaemon } from "./launch.cjs";

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "qcc-launch-"));
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

it("looks for the socket and the data where qccd does", () => {
  expect(defaultSocket({ QCC_SOCKET: "/s", XDG_RUNTIME_DIR: "/r" }, "/h")).toBe("/s");
  expect(defaultSocket({ XDG_RUNTIME_DIR: "/r" }, "/h")).toBe("/r/qcc/qccd.sock");
  expect(defaultSocket({ XDG_DATA_HOME: "/d" }, "/h")).toBe("/d/qcc/qccd.sock");
  expect(defaultSocket({}, "/h")).toBe("/h/.local/share/qcc/qccd.sock");
  expect(defaultDataDir({ QCC_DATA_DIR: "/data" }, "/h")).toBe("/data");
});

it("starts the daemon beside the app, unless told another or there is none", () => {
  expect(daemonProgram({}, join(dir, "qcc-desktop"))).toBe("qccd");
  writeFileSync(join(dir, "qccd"), "");
  expect(daemonProgram({}, join(dir, "qcc-desktop"))).toBe(join(dir, "qccd"));
  expect(daemonProgram({ QCC_DAEMON_BIN: "/other" }, join(dir, "qcc-desktop"))).toBe("/other");
});

it("starts the daemon with its log and the environment the app was started with", async () => {
  const program = join(dir, "qccd");
  writeFileSync(program, "#!/bin/sh\necho started; env >&2\n", { mode: 0o755 });
  const data = join(dir, "data");
  await launchDaemon({ PATH: process.env.PATH, QCC_DAEMON_BIN: program, QCC_DATA_DIR: data, ELECTRON_RUN_AS_NODE: "1", KEPT: "yes" });
  const log = () => (existsSync(join(data, "qccd.log")) ? readFileSync(join(data, "qccd.log"), "utf8") : "");
  await expect.poll(log).toContain("KEPT=yes");
  expect(log()).toContain("started");
  expect(log()).not.toContain("ELECTRON");
});

it("rejects when the daemon cannot be started", async () => {
  await expect(launchDaemon({ QCC_DAEMON_BIN: join(dir, "none"), QCC_DATA_DIR: dir })).rejects.toThrow("ENOENT");
});

it("gives other programs the user's environment, not the app's", () => {
  expect(
    outerEnv({
      HOME: "/h",
      CHROME_BIN: "/usr/bin/chromium",
      CHROME_DESKTOP: "qcc-desktop.desktop",
      APPDIR: "/tmp/.mount_qcc",
      XDG_CURRENT_DESKTOP: "Unity",
      ORIGINAL_XDG_CURRENT_DESKTOP: "ubuntu:GNOME",
      GSETTINGS_SCHEMA_DIR: "/nix/store/x",
      QCC_LAUNCHER_SET: "GSETTINGS_SCHEMA_DIR CHROME_DEVEL_SANDBOX",
    }),
  ).toEqual({ HOME: "/h", CHROME_BIN: "/usr/bin/chromium", XDG_CURRENT_DESKTOP: "ubuntu:GNOME" });
});
