// QA helper. Use only a known synthetic offline invocation captured from the
// isolated test client. Prepare immutable runtime material independently of the
// player-data ZIP, then invoke Java directly without the launcher.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs/promises";
import { createWriteStream } from "node:fs";
import path from "node:path";

const [mode, specPath, target] = process.argv.slice(2);
if (!["runtime", "reopen"].includes(mode) || ![specPath, target].every((p) => p && path.isAbsolute(p))) {
  throw Error("Use runtime|reopen <offline-java-witness.json> <absolute isolated destination>");
}
const spec = JSON.parse(await fs.readFile(specPath, "utf8"));
const sandbox = await fs.realpath(path.dirname(specPath));
const scope = (p) => {
  const relative = path.relative(sandbox, p);
  return relative && !relative.startsWith("..") && !path.isAbsolute(relative);
};
assert.ok(scope(spec.game) && scope(target), "both game paths must belong to the same acceptance lab");
assert.notEqual(path.resolve(target).toLowerCase(), path.resolve(spec.game).toLowerCase());
assert.ok(path.isAbsolute(spec.exe) && /javaw?\.exe$/i.test(spec.exe));
const argv = spec.argv;
const flag = (name) => argv[argv.indexOf(name) + 1];
assert.ok(argv.includes("--uuid") && argv.includes("--userType"));
assert.equal(flag("--userType"), "legacy");
assert.match(flag("--uuid"), /^[0-9a-f]{32}$/i);
for (const arg of ["--accessToken", "--session"]) {
  if (argv.includes(arg)) assert.equal(flag(arg), flag("--uuid"));
}
assert.equal(path.resolve(flag("--gameDir")).toLowerCase(), path.resolve(spec.game).toLowerCase());
assert.ok(!argv.some((arg) => /^@|^-javaagent:|^-agentpath:/.test(arg)), "unexpected argument indirection");

const runtime = ["versions", "libraries", "assets", "cache/natives"];
if (mode === "runtime") {
  await fs.mkdir(target);
  for (const dir of runtime) {
    const source = path.join(spec.game, dir);
    assert.ok((await fs.lstat(source)).isDirectory());
    const output = path.join(target, dir);
    await fs.mkdir(path.dirname(output), { recursive: true });
    await fs.cp(source, output, {
      recursive: true, force: false, errorOnExist: true,
      filter: async (item) => {
        const meta = await fs.lstat(item);
        assert.ok(meta.isFile() || meta.isDirectory(), "external link is not a portable runtime: " + item);
        return true;
      },
    });
  }
  // Include no saves, config, mods, profiles, credentials or launch state.
  console.log(JSON.stringify({ runtime: target, prepared: runtime }));
} else {
  await assert.rejects(fs.lstat(spec.game), { code: "ENOENT" });
  await fs.lstat(path.join(target, "saves/IsolationLab/level.dat"));
  await fs.lstat(path.join(target, "YLMCL-MIGRATION.json"));
  for (const dir of runtime) assert.ok((await fs.lstat(path.join(target, dir))).isDirectory());
  const nativeRoot = (p) => p.replaceAll("\\", "/").toLowerCase();
  const source = spec.game;
  const escape = (value) => value.replace(/[.*+?^$${}()|[\]\\]/g, "\\$&");
  const prefix = new RegExp(escape(source).replaceAll("\\\\", "[/\\\\]"), "gi");
  const rebased = argv.map((arg) => arg.replaceAll(prefix, () => target));
  assert.ok(rebased.every((arg) => !nativeRoot(arg).includes(nativeRoot(path.dirname(path.dirname(path.dirname(source)))))));
  assert.equal(path.resolve(rebased[argv.indexOf("--gameDir") + 1]), path.resolve(target));
  const log = createWriteStream(path.join(target, "independent-java.log"), { flags: "wx" });
  const child = spawn(spec.exe, rebased, { cwd: target, stdio: ["ignore", "pipe", "pipe"] });
  child.stdout.pipe(log, { end: false });
  child.stderr.pipe(log, { end: false });
  child.once("error", (error) => { console.error(error.message); process.exitCode = 1; });
  child.once("close", (code, signal) => {
    log.end();
    console.log(JSON.stringify({ pid: child.pid, code, signal, target, launcherUsed: false }));
    if (code !== 0) process.exitCode = 1;
  });
  console.log(JSON.stringify({ pid: child.pid, target, launcherUsed: false }));
}
