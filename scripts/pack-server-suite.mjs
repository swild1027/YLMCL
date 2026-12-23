import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { createHash, createPublicKey, sign } from "node:crypto";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
// The closed beta signs in memory. The offline production CLI still accepts
// a protected PEM path. Only the transport changes, not the suite format.
export function packServerSuite(binary, key, destination, permissionBridge,
  publicHex = process.env.YLMCL_SUITE_PUBLIC_KEY, floor = process.env.YLMCL_SUITE_MIN_LAUNCHER ?? "0.0.0") {
  if (!/^[0-9a-f]{64}$/i.test(publicHex || "")) throw Error("Invalid host trust key");
  const expected = Buffer.from(publicHex, "hex");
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
    ]);
    const files = {};
    for (const [name, source] of inputs) {
      const bytes = fs.readFileSync(source);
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
        min_launcher: floor,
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
        windowsHide: true,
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
      "ylmcl-server-suite.exe",
      "release.json",
      "release.sig",
      "YlmclPermissions.jar",
    ])
      fs.rmSync(path.join(dir, file), { force: true });
    fs.rmdirSync(dir);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [binary, privateKey, destination, permissionBridge] = process.argv.slice(2);
  if (!binary || !privateKey || !destination || !permissionBridge) {
    throw Error(
      "Usage: node scripts/pack-server-suite.mjs <release exe> <Ed25519 PEM> <new package.zip> <built YlmclPermissions.jar>",
    );
  }
  packServerSuite(binary, fs.readFileSync(privateKey), destination, permissionBridge);
}
