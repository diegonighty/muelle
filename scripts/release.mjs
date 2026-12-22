// Builds the signed installer and the files a release needs. See CONTRIBUTING.md.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const { version } = JSON.parse(readFileSync("package.json", "utf8"));
const { repository } = JSON.parse(
  execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], { encoding: "utf8" }),
).packages.find(({ name }) => name === "muelle");
const target = resolve(process.env.CARGO_TARGET_DIR ?? "target");
const output = join(target, "publish");
const key = process.env.TAURI_SIGNING_PRIVATE_KEY ?? join(homedir(), ".tauri", "muelle.key");

// The paths of this computer, with the name of its user, stay out of the program.
const remap = [
  [join(homedir(), ".cargo"), "cargo"],
  [join(homedir(), ".rustup"), "rustup"],
  [target, "target"],
  [resolve("."), "muelle"],
].map(([from, to]) => `--remap-path-prefix=${from}=${to}`);

execFileSync(
  process.execPath,
  [
    "node_modules/@tauri-apps/cli/tauri.js",
    "build",
    "--bundles",
    "nsis",
    "--config",
    "src-tauri/tauri.release.conf.json",
  ],
  {
    stdio: "inherit",
    env: {
      ...process.env,
      TAURI_SIGNING_PRIVATE_KEY: key,
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD: process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "",
      CARGO_ENCODED_RUSTFLAGS: remap.join("\x1f"),
    },
  },
);

const installer = `Muelle_${version}_x64-setup.exe`;
const built = join(target, "release", "bundle", "nsis", installer);
rmSync(output, { recursive: true, force: true });
mkdirSync(output, { recursive: true });
copyFileSync(built, join(output, installer));

const manifest = {
  version,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": {
      signature: readFileSync(`${built}.sig`, "utf8"),
      url: `${repository}/releases/download/v${version}/${installer}`,
    },
  },
};
writeFileSync(join(output, "latest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
const checksum = createHash("sha256").update(readFileSync(built)).digest("hex");
writeFileSync(join(output, "SHA256SUMS.txt"), `${checksum}  ${installer}\n`);
console.log(`Ready to publish: ${output}`);
