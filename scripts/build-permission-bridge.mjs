// Compile only against the two pinned public APIs. The server supplies them at runtime.
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const [jdk, bukkit, luckperms, output] = process.argv.slice(2);
if (!output)
  throw Error(
    "Usage: node scripts/build-permission-bridge.mjs <JDK 21> <Spigot shaded API> <LuckPerms API> <output.jar>",
  );
for (const [jar, expected] of [
  [bukkit, "ca73c014c34073a379da186eadf2b65d9e24875686aa79c7a7d9bb536bf34af7"],
  [
    luckperms,
    "086e3971ea63c0b5ad567881b2dfd955acbbffa24fe85ceac8abf54b114ce986",
  ],
]) {
  if (createHash("sha256").update(readFileSync(jar)).digest("hex") !== expected)
    throw Error("API checksum mismatch: " + jar);
}
const source = fileURLToPath(
  new URL("../server-permissions/", import.meta.url),
);
const stage = mkdtempSync(path.join(tmpdir(), "ylmcl-permission-build-"));
const bin = (tool) =>
  path.join(jdk, "bin", tool + (process.platform === "win32" ? ".exe" : ""));
try {
  execFileSync(
    bin("javac"),
    [
      "-proc:none",
      "--release",
      "17",
      "-g:none",
      "-encoding",
      "UTF-8",
      "-cp",
      [bukkit, luckperms].join(path.delimiter),
      "-d",
      stage,
      path.join(source, "PermissionReader.java"),
    ],
    { stdio: "inherit" },
  );
  writeFileSync(
    path.join(stage, "plugin.yml"),
    readFileSync(path.join(source, "plugin.yml"), "utf8").replace(
      /\r\n/g,
      "\n",
    ),
  );
  execFileSync(
    bin("jar"),
    [
      "--create",
      "--file",
      path.resolve(output),
      "--no-manifest",
      "--date=2024-01-01T00:00:00Z",
      "-C",
      stage,
      "plugin.yml",
      "-C",
      stage,
      "org/ylmcl/permissions/PermissionReader.class",
    ],
    { stdio: "inherit" },
  );
} finally {
  rmSync(stage, { recursive: true, force: true });
}
