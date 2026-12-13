import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { fileURLToPath } from "node:url";
import { buildSuiteAssets } from "./server-suite-assets.mjs";
import { spawnSync } from "node:child_process";
import { createHash, createPublicKey, sign } from "node:crypto";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const [binary, privateKey, destination, permissionBridge] = process.argv.slice(2);
if (!binary || !privateKey || !destination || !permissionBridge) {
  throw Error(
    "Usage: node scripts/pack-server-suite.mjs <release exe> <Ed25519 PEM> <new package.zip> <built YlmclPermissions.jar>",
  );
}
const key = fs.readFileSync(privateKey);
const expected = Buffer.from(process.env.YLMCL_SUITE_PUBLIC_KEY || "", "hex");
const pub = createPublicKey(key).export({ format: "jwk" });
if (
  pub.crv !== "Ed25519" ||
  !Buffer.from(pub.x, "base64url").equals(expected)
) {
  throw Error("Signing key does not match the host trust key");
}
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ylmcl-suite-pack-"));
try {
  const inputs = new Map([
    ["ylmcl-server-suite.exe", binary],
    ["YlmclPermissions.jar", permissionBridge],
    ["command_block.png", path.join(root, "frontend/src/assets/covers/command_block.png")],
    ...["index.html", "console.css", "console.js"].map((name) => [
      name,
      path.join(root, "server-suite-ui", name),
    ]),
  ]);
  const files = {};
  const ui = await buildSuiteAssets();
  for (const [name, source] of inputs) {
    const bytes = ui[name] ?? fs.readFileSync(source);
    fs.writeFileSync(path.join(dir, name), bytes);
    files[name] = {
      size: bytes.length,
      sha256: createHash("sha256").update(bytes).digest("hex"),
    };
  }
  const version = fs
    .readFileSync(
      path.join(root, "crates/ylmcl-server-suite/Cargo.toml"),
      "utf8",
    )
    .match(/^version = "([^"]+)"/m)[1];
  const manifest = Buffer.from(
    JSON.stringify({
      id: "ylmcl.server-suite",
      version,
      platform: "windows-x64",
      protocol: 1,
      // Keep protocol-1 compatibility unless a real breaking change requires a floor.
      min_launcher: process.env.YLMCL_SUITE_MIN_LAUNCHER ?? "0.0.0",
      files,
    }),
  );
  fs.writeFileSync(path.join(dir, "release.json"), manifest);
  fs.writeFileSync(path.join(dir, "release.sig"), sign(null, manifest, key));
  const result = spawnSync(
    "pwsh",
    [
      "-NoProfile",
      "-Command",
      "$ErrorActionPreference='Stop'; [IO.Compression.ZipFile]::CreateFromDirectory($env:YLMCL_PACK_DIR,$env:YLMCL_PACK_OUT)",
    ],
    {
      stdio: "inherit",
      env: {
        ...process.env,
        YLMCL_PACK_DIR: dir,
        YLMCL_PACK_OUT: path.resolve(destination),
      },
    },
  );
  if (result.status !== 0) throw Error("Could not create package");
} finally {
  for (const file of [
    "command_block.png",
    "ylmcl-server-suite.exe",
    "index.html",
    "console.css",
    "console.js",
    "release.json",
    "release.sig",
    "YlmclPermissions.jar",
  ])
    fs.rmSync(path.join(dir, file), { force: true });
  fs.rmdirSync(dir);
}
