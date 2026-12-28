// Puts the built app together with Electron, and that into what a release publishes.
//
//   node electron/build/package.mjs window OUT [--electron DIR] [--bin DIR]
//     A folder with the app in it: OUT/qcc-desktop, or OUT/qcc.app on macOS. Electron is
//     downloaded unless DIR has it (Nix); --bin has the qccd, qcc and qcc-speech to carry.
//   node electron/build/package.mjs bundles OUT --bin DIR
//     The .deb and the AppImage, or the .dmg on macOS, which is for Apple silicon only.
//
// `pnpm run build` and `pnpm run build:electron` come first. electron-builder would do most of
// this, but its AppImage starts Chromium without the sandbox when it is not available.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

import { createPackage } from "@electron/asar";
import { flipFuses, FuseV1Options, FuseVersion } from "@electron/fuses";

import { productVersion, STAGE } from "./stage.mjs";

const DESKTOP = resolve(import.meta.dirname, "../..");
const ASSETS = import.meta.dirname;
const ICONS = join(DESKTOP, "electron/icons");
/** The program's name on every system, and of the .deb's folder and icons. */
const PROGRAM = "qcc-desktop";
const BINARIES = ["qccd", "qcc", "qcc-speech"];
const APPIMAGE_RUNTIME = {
  url: "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64",
  sha256: "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
};
const MICROPHONE = "qcc listens only while you dictate a message, to turn what you say into text.";

const run = (program, ...args) => execFileSync(program, args, { stdio: ["ignore", "inherit", "inherit"] });

/** The app's own files, as they go into the archive. */
function appFiles(work) {
  const app = join(work, "app");
  fs.cpSync(STAGE, app, { recursive: true });
  fs.cpSync(join(DESKTOP, "dist"), join(app, "web"), { recursive: true });
  return app;
}

/** Electron's own switches: nobody turns the installed app into a Node or a debugger. */
function setFuses(program, darwin) {
  return flipFuses(program, {
    version: FuseVersion.V1,
    strictlyRequireAllFuses: false,
    resetAdHocDarwinSignature: false,
    [FuseV1Options.RunAsNode]: false,
    [FuseV1Options.EnableNodeOptionsEnvironmentVariable]: false,
    [FuseV1Options.EnableNodeCliInspectArguments]: false,
    [FuseV1Options.OnlyLoadAppFromAsar]: true,
    [FuseV1Options.GrantFileProtocolExtraPrivileges]: false,
    // Electron checks the archive on macOS only.
    [FuseV1Options.EnableEmbeddedAsarIntegrityValidation]: darwin,
  });
}

/**
 * Chromium's own texts, of which the app shows almost none, in English only. `extension` is that
 * of languages on this system: on macOS they lie beside `resources.pak`, which holds the styles
 * every page starts from.
 */
function dropLocales(dir, extension, keep) {
  for (const name of fs.readdirSync(dir)) {
    if (name.endsWith(extension) && name !== keep) fs.rmSync(join(dir, name), { recursive: true });
  }
}

function addBinaries(from, to) {
  if (!from) return;
  for (const name of BINARIES) {
    fs.copyFileSync(join(from, name), join(to, name));
    fs.chmodSync(join(to, name), 0o755);
  }
}

async function packaged(app, work, platform) {
  const { packager } = await import("@electron/packager");
  const electron = JSON.parse(fs.readFileSync(join(DESKTOP, "node_modules/electron/package.json"), "utf8")).version;
  const [out] = await packager({
    dir: app,
    out: join(work, "packaged"),
    name: "qcc",
    executableName: PROGRAM,
    electronVersion: electron,
    appVersion: productVersion(),
    platform,
    arch: platform === "darwin" ? "arm64" : process.arch,
    asar: true,
    prune: false,
    quiet: true,
    appBundleId: "dev.qcc.desktop",
    appCategoryType: "public.app-category.developer-tools",
    icon: join(ICONS, "icon.icns"),
    usageDescription: { Microphone: MICROPHONE },
  });
  return out;
}

async function linuxWindow(target, { app, work, electron, bin }) {
  if (electron) {
    // Copied without the modes of the Nix store, where nothing can be written.
    run("cp", "-rL", "--no-preserve=mode,ownership", electron, target);
    fs.rmSync(join(target, "resources/default_app.asar"));
    fs.renameSync(join(target, "electron"), join(target, PROGRAM));
    for (const name of [PROGRAM, "chrome_crashpad_handler"]) fs.chmodSync(join(target, name), 0o755);
    await createPackage(app, join(target, "resources/app.asar"));
  } else {
    fs.renameSync(await packaged(app, work, "linux"), target);
  }
  await setFuses(join(target, PROGRAM), false);
  dropLocales(join(target, "locales"), ".pak", "en-US.pak");
  // It works only as root's, which it is in the .deb; one that is not stops the app.
  fs.renameSync(join(target, "chrome-sandbox"), join(work, "chrome-sandbox"));
  addBinaries(bin, target);
}

async function macWindow(target, { app, work, bin }) {
  fs.renameSync(join(await packaged(app, work, "darwin"), "qcc.app"), target);
  const contents = join(target, "Contents");
  // The packager puts the program's name here, and the microphone's question would show it.
  const info = join(contents, "Info.plist");
  const named = /(<key>CFBundleDisplayName<\/key>\s*<string>)[^<]*/;
  fs.writeFileSync(info, fs.readFileSync(info, "utf8").replace(named, "$1qcc"));
  await setFuses(join(contents, "MacOS", PROGRAM), true);
  dropLocales(join(contents, "Resources"), ".lproj", "en.lproj");
  const framework = join(contents, "Frameworks/Electron Framework.framework/Versions/A/Resources");
  dropLocales(framework, ".lproj", "en.lproj");
  addBinaries(bin, join(contents, "MacOS"));
  if (process.platform === "darwin") signAdHoc(target);
  else console.error("not signed: codesign is only on macOS");
}

/** No identity, so Gatekeeper still objects, but Apple silicon runs nothing without a signature. */
function signAdHoc(app) {
  const frameworks = join(app, "Contents/Frameworks");
  const sign = (path, ...options) => run("codesign", "--force", "--sign", "-", ...options, path);
  const entitled = ["--entitlements", join(ASSETS, "entitlements.plist")];
  const framework = join(frameworks, "Electron Framework.framework");
  // From the inside out: a signature covers those of what is inside.
  for (const dir of [join(framework, "Versions/A/Libraries"), join(framework, "Versions/A/Helpers")]) {
    if (fs.existsSync(dir)) for (const name of fs.readdirSync(dir)) if (!name.endsWith(".json")) sign(join(dir, name));
  }
  for (const name of fs.readdirSync(frameworks)) {
    if (name.endsWith(".framework") && name !== "Electron Framework.framework") sign(join(frameworks, name));
  }
  sign(framework);
  for (const name of fs.readdirSync(frameworks)) if (name.endsWith(".app")) sign(join(frameworks, name), ...entitled);
  for (const name of BINARIES) {
    const binary = join(app, "Contents/MacOS", name);
    if (fs.existsSync(binary)) sign(binary);
  }
  sign(app, ...entitled);
  run("codesign", "--verify", "--deep", "--strict", app);
}

async function makeWindow(out, options) {
  const app = appFiles(options.work);
  const darwin = process.platform === "darwin" || options.platform === "darwin";
  const target = join(out, darwin ? "qcc.app" : PROGRAM);
  fs.rmSync(target, { recursive: true, force: true });
  await (darwin ? macWindow : linuxWindow)(target, { ...options, app });
  return target;
}

function writeFile(path, text, mode = 0o644) {
  fs.mkdirSync(join(path, ".."), { recursive: true });
  fs.writeFileSync(path, text);
  fs.chmodSync(path, mode);
}

function kilobytes(dir) {
  return Number(execFileSync("du", ["-sk", "--apparent-size", dir], { encoding: "utf8" }).split("\t")[0]);
}

function makeDeb(window, out, { work }) {
  const root = join(work, "deb");
  const library = join(root, "usr/lib", PROGRAM);
  fs.mkdirSync(join(root, "usr/lib"), { recursive: true });
  run("cp", "-a", window, library);
  // Setuid root, as Chrome's own package has it: the sandbox where user namespaces are closed
  // to programs, as on Ubuntu 23.10 and later.
  fs.copyFileSync(join(work, "chrome-sandbox"), join(library, "chrome-sandbox"));
  fs.mkdirSync(join(root, "usr/bin"), { recursive: true });
  for (const name of [PROGRAM, ...BINARIES]) fs.symlinkSync(`../lib/${PROGRAM}/${name}`, join(root, "usr/bin", name));
  writeFile(join(root, "usr/share/applications/qcc.desktop"), fs.readFileSync(join(ASSETS, "qcc.desktop")));
  for (const [file, size] of [["32x32.png", "32x32"], ["128x128.png", "128x128"], ["128x128@2x.png", "256x256"]]) {
    writeFile(join(root, `usr/share/icons/hicolor/${size}/apps/${PROGRAM}.png`), fs.readFileSync(join(ICONS, file)));
  }
  const size = kilobytes(root);
  writeFile(
    join(root, "DEBIAN/control"),
    `Package: qcc
Version: ${productVersion()}
Architecture: amd64
Installed-Size: ${size}
Maintainer: qcc
Priority: optional
Section: devel
Homepage: https://github.com/quantk/qcc
Depends: libgtk-3-0t64 | libgtk-3-0, libnss3, libasound2t64 | libasound2, libgbm1, libxss1, libnotify4, xdg-utils, ca-certificates
Description: A control center for coding agents
`,
  );
  run("chmod", "-R", "u=rwX,go=rX", root);
  fs.chmodSync(join(library, "chrome-sandbox"), 0o4755);
  run("dpkg-deb", "--root-owner-group", "-Zxz", "--build", root, join(out, `qcc_${productVersion()}_amd64.deb`));
}

/** GitHub drops a connection now and then, which must not fail a release. */
async function download(url, attempts = 5) {
  for (let attempt = 1; ; attempt++) {
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(60_000) });
      if (!response.ok) throw new Error(`the server answered ${response.status}`);
      return Buffer.from(await response.arrayBuffer());
    } catch (error) {
      const reason = error.cause?.message ?? error.message;
      if (attempt === attempts) throw new Error(`cannot download ${url}: ${reason}`);
      console.error(`downloading ${url} failed (${reason}), trying again`);
      await new Promise((done) => setTimeout(done, attempt * 3000));
    }
  }
}

async function makeAppImage(window, out, { work }) {
  const root = join(work, "AppDir");
  run("cp", "-a", window, root);
  writeFile(join(root, "AppRun"), fs.readFileSync(join(ASSETS, "AppRun")), 0o755);
  writeFile(join(root, "qcc.desktop"), fs.readFileSync(join(ASSETS, "qcc.desktop"), "utf8").replace(/^Icon=.*$/m, "Icon=qcc"));
  // For install.sh, which knows where the unpacked app ends up.
  writeFile(join(root, "apparmor-profile"), fs.readFileSync(join(ASSETS, "apparmor-profile")));
  // install.sh takes the icon of the menu entry from here.
  for (const name of ["qcc.png", ".DirIcon"]) fs.copyFileSync(join(ICONS, "128x128@2x.png"), join(root, name));

  const runtime = await download(APPIMAGE_RUNTIME.url);
  const sum = createHash("sha256").update(runtime).digest("hex");
  if (sum !== APPIMAGE_RUNTIME.sha256) throw new Error(`the AppImage runtime has another checksum: ${sum}`);

  const files = join(work, "files.squashfs");
  run("mksquashfs", root, files, "-root-owned", "-noappend", "-no-progress", "-quiet", "-comp", "zstd", "-Xcompression-level", "19");
  const image = join(out, `qcc_${productVersion()}_amd64.AppImage`);
  fs.writeFileSync(image, runtime);
  fs.appendFileSync(image, fs.readFileSync(files));
  fs.chmodSync(image, 0o755);
}

function makeDmg(window, out, { work }) {
  const root = join(work, "dmg");
  fs.mkdirSync(root);
  run("ditto", window, join(root, "qcc.app"));
  fs.symlinkSync("/Applications", join(root, "Applications"));
  const image = join(out, `qcc_${productVersion()}_aarch64.dmg`);
  run("hdiutil", "create", "-volname", "qcc", "-srcfolder", root, "-fs", "HFS+", "-format", "ULMO", "-ov", image);
}

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    electron: { type: "string" },
    bin: { type: "string" },
    // For looking at the macOS app from another system.
    platform: { type: "string", default: process.platform },
  },
});
const [what, to] = positionals;
if (!["window", "bundles"].includes(what) || !to) throw new Error("usage: package.mjs window|bundles OUT [options]");
const out = resolve(to);
fs.mkdirSync(out, { recursive: true });
// Beside the result, so that moving into place is a rename.
const work = fs.mkdtempSync(join(out, ".work-"));
try {
  const options = { ...values, work, app: join(work, "app") };
  if (what === "window") {
    await makeWindow(out, options);
  } else {
    if (!values.bin) throw new Error("the bundles carry qccd, qcc and qcc-speech: say where they are with --bin");
    const window = await makeWindow(work, options);
    if (process.platform === "darwin") makeDmg(window, out, options);
    else {
      makeDeb(window, out, options);
      await makeAppImage(window, out, options);
    }
  }
} finally {
  fs.rmSync(work, { recursive: true, force: true });
}
