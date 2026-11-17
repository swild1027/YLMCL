import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFile, lstat, mkdir, writeFile } from "node:fs/promises";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

export function isProductionPath(path) {
  return /^(Cargo\.(toml|lock)|\.cargo\/config(\.toml)?|rust-toolchain(\.toml)?|frontend\/(index\.html|package\.json|pnpm-(lock|workspace)\.yaml|vite\.config\.ts|tsconfig[^/]*\.json|src\/.*|public\/.*|src-tauri\/(Cargo\.(toml|lock)|build\.rs|tauri\.conf\.json|src\/.*|capabilities\/.*|icons\/.*))|crates\/[^/]+\/(Cargo\.toml|build\.rs|src\/.*))$/.test(path);
}

export async function fingerprintCandidate(root) {
  const git = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8", windowsHide: true });
  const paths = [...new Set(git("ls-files", "--cached", "--others", "--exclude-standard", "-z").split("\0").filter(isProductionPath))].sort();
  const files = [], deleted = [];
  for (const path of paths) {
    const full = resolve(root, path);
    let stat;
    try { stat = await lstat(full); } catch (cause) {
      if (cause.code === "ENOENT") { deleted.push(path); continue; }
      throw cause;
    }
    if (!stat.isFile() || stat.isSymbolicLink()) throw Error(`unsupported production file: ${path}`);
    const bytes = await readFile(full);
    files.push({ path, bytes: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") });
  }
  if (!files.some((f) => f.path === "Cargo.lock") || !files.some((f) => f.path === "frontend/src-tauri/Cargo.lock")) throw Error("both Cargo locks are required");
  const canonical = files.map((f) => `${f.path}\0${f.sha256}\n`).join("") + deleted.map((p) => `deleted\0${p}\n`).join("");
  return { schema_version: 1, captured_at: new Date().toISOString(), git_head: git("rev-parse", "HEAD").trim(),
    production_sha256: createHash("sha256").update(canonical).digest("hex"), files, deleted,
    limits: "Production files and explicit build inputs only. No environment variables, toolchain binaries, tests, docs, ignored files or gitignored local assets. This is source binding, not reproducible-binary proof." };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
    const result = await fingerprintCandidate(root);
    const output = resolve(root, process.argv[2] ?? "target/m1-final-cli/candidate.json");
    await mkdir(dirname(output), { recursive: true });
    await writeFile(output, JSON.stringify(result, null, 2));
    console.log(JSON.stringify({ output, files: result.files.length, production_sha256: result.production_sha256 }));
  } catch (cause) { console.error(cause.message); process.exitCode = 1; }
}
