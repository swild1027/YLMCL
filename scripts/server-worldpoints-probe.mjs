// Run against an isolated, stopped Paper test-world copy. Never modifies the supplied source.
// The two traces are controlled file changes, not a claim about player movement or server tick time.
import fs from "node:fs/promises";
import path from "node:path";
import assert from "node:assert/strict";
import { randomUUID, createHash, createCipheriv } from "node:crypto";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";
const [binary, parent, source] = process.argv.slice(2);
if (![binary, parent, source].every((p) => p && path.isAbsolute(p)))
  throw Error(
    "Expected suite binary, scratch parent, and read-only Paper test server (absolute paths)",
  );
const run = promisify(execFile),
  dir = await fs.mkdtemp(path.join(parent, "worldpoints-"));
const worlds = ["world", "world_nether", "world_the_end"];
async function inventory(root, rel = "", out = {}) {
  for (const e of await fs.readdir(path.join(root, rel), {
    withFileTypes: true,
  })) {
    if (e.name === "session.lock") continue;
    const key = path.join(rel, e.name);
    if (e.isDirectory()) await inventory(root, key, out);
    else if (e.isFile())
      out[key] = createHash("sha256")
        .update(await fs.readFile(path.join(root, key)))
        .digest("hex");
    else throw Error("unexpected special file " + key);
  }
  return out;
}
const report = {
  scope:
    "Offline copies of existing Paper worlds. Changes are controlled header edits or new unique bytes, not recorded gameplay. Repository bytes are file lengths.",
  traces: [],
};
for (const trace of ["local-edit", "new-data"]) {
  const data = path.join(dir, trace + "-manager"),
    root = path.join(dir, trace + "-source");
  await fs.mkdir(root);
  for (const w of worlds)
    await fs.cp(path.join(source, w), path.join(root, w), {
      recursive: true,
      filter: async (p) =>
        path.basename(p) !== "session.lock" &&
        !(await fs.lstat(p)).isSymbolicLink(),
    });
  let id;
  const rpc = async (op, args = {}) => {
    const child = run(binary, ["request", data], {
      windowsHide: true,
      maxBuffer: 16 * 1024 * 1024,
    });
    child.child.stdin.end(JSON.stringify({ protocol: 1, op, id, ...args }));
    const r = JSON.parse((await child).stdout);
    if (r.error) throw Error(r.error);
    return r.value;
  };
  id = (await rpc("register", { root })).id;
  const regions = await fs.readdir(path.join(root, "world", "region"));
  const region = path.join(
    root,
    "world",
    "region",
    regions.find((s) => s.endsWith(".mca")),
  );
  const header = await fs.readFile(region);
  let slot = 0;
  while (slot < 1024 && !header.readUInt32BE(4 * slot)) slot++;
  assert.ok(slot < 1024);
  const allocations = {};
  const ids = [],
    checks = new Map(),
    sizes = [],
    elapsed = [];
  let totalLogical = 0;
  for (let i = 1; i <= 30; i++) {
    if (i > 1 && trace === "local-edit") {
      const f = await fs.open(region, "r+");
      try {
        const v = Buffer.alloc(4);
        v.writeUInt32BE(1700000000 + i);
        await f.write(v, 0, 4, 4096 + slot * 4);
      } finally {
        await f.close();
      }
    } else if (i > 1) {
      const iv = Buffer.alloc(16);
      iv.writeUInt32BE(i, 0);
      const c = createCipheriv("aes-256-ctr", Buffer.alloc(32, 23), iv);
      await fs.writeFile(
        path.join(root, "world", "growth-" + i + ".bin"),
        c.update(Buffer.alloc(512 * 1024)),
      );
    }
    const start = performance.now();
    const point = await rpc("createWorldPoint", {
      name: "Point " + i,
      requestId: randomUUID().replaceAll("-", ""),
    });
    elapsed.push(Math.round(performance.now() - start));
    ids.push(point.id);
    totalLogical += point.logicalBytes;
    const listing = await rpc("worldPoints");
    sizes.push(listing.repositoryBytes);
    if ([1, 10, 30].includes(i)) {
      const script = fileURLToPath(
        new URL("./windows-repository-size.ps1", import.meta.url),
      );
      const measured = JSON.parse(
        (
          await run(
            "pwsh",
            [
              "-NoProfile",
              "-File",
              script,
              "-Directory",
              path.join(data, "servers", id, "worldpoints"),
            ],
            { windowsHide: true },
          )
        ).stdout,
      );
      assert.equal(measured.fileBytes, listing.repositoryBytes);
      allocations[i] = measured.allocatedFileBytes;
    }
    assert.equal(listing.points.length, i);
    if ([1, 15, 30].includes(i)) {
      const files = {};
      for (const w of worlds) await inventory(root, w, files);
      checks.set(i, files);
    }
  }
  for (const [index, expected] of checks) {
    const dest = path.join(dir, trace + "-restore-" + index);
    await rpc("restoreWorldPoint", {
      point: ids[index - 1],
      destination: dest,
      requestId: randomUUID().replaceAll("-", ""),
    });
    assert.deepEqual(
      await inventory(dest),
      expected,
      "all restored bytes at " + index,
    );
  }
  const safety = await rpc("applyWorldPoint", {
    point: ids[0],
    requestId: randomUUID().replaceAll("-", ""),
  });
  const applied = {};
  for (const w of worlds) await inventory(root, w, applied);
  assert.deepEqual(applied, checks.get(1));
  await rpc("applyWorldPoint", {
    point: safety.safety,
    requestId: randomUUID().replaceAll("-", ""),
  });
  const undone = {};
  for (const w of worlds) await inventory(root, w, undone);
  assert.deepEqual(undone, checks.get(30));
  const out = {
    trace,
    points: 30,
    allocatedFileBytes: allocations,
    firstBytes: sizes[0],
    repositoryBytes: sizes.at(-1),
    totalLogicalBytes: totalLogical,
    additional29: sizes.at(-1) - sizes[0],
    medianMs: [...elapsed].sort((a, b) => a - b)[15],
    verified: [1, 15, 30],
    sizes,
    elapsed,
  };
  report.traces.push(out);
  console.log(JSON.stringify({ ...out, sizes: undefined, elapsed: undefined }));
  await fs.writeFile(
    path.join(dir, "measurements.json"),
    JSON.stringify(report, null, 2),
  );
}
console.log(dir);
