// Real Cobblemon + BEconomy fixture. All writes are confined to a fresh scratch.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { createHash, randomUUID } from "node:crypto";
import { setTimeout as sleep } from "node:timers/promises";
import { managerRpc } from "../../server-adapters/forge-1.20.1/preview.mjs";
import { stopQaServer } from "./stop-server.mjs";
const [scratch, exe, java, source, probe, format = "nbt"] =
  process.argv.slice(2);
for (const p of [scratch, exe, java, source, probe])
  assert.ok(path.isAbsolute(p));
assert.ok(["nbt", "json"].includes(format));
assert.equal(
  (await fs.readFile(path.join(source, "eula.txt"), "utf8")).trim(),
  "eula=true",
);
const run = await fs.mkdtemp(path.join(scratch, format + "-"));
console.log(run);
const root = path.join(run, "server"),
  box = path.join(run, "qa");
await fs.mkdir(root);
await fs.mkdir(box);
for (const n of [
  "mods",
  "config",
  "world",
  "fabric-server-launch.jar",
  "server.jar",
  "eula.txt",
])
  await fs.cp(path.join(source, n), path.join(root, n), {
    recursive: true,
    filter: (p) => path.basename(p) !== "session.lock",
  });
await fs.symlink(
  path.join(source, "libraries"),
  path.join(root, "libraries"),
  "junction",
);
await fs.copyFile(probe, path.join(root, "fixture-probe.jar"));
await fs.writeFile(
  path.join(root, "server.properties"),
  "server-ip=127.0.0.1\nserver-port=0\nonline-mode=false\nenable-rcon=false\nenable-query=false\nview-distance=2\nsimulation-distance=3\n",
);
const config = path.join(root, "config/cobblemon/main.json");
const cfg = JSON.parse(await fs.readFile(config));
cfg.pokemonSaveIntervalSeconds = 120;
cfg.storageFormat = format;
await fs.writeFile(config, JSON.stringify(cfg));
const call = managerRpc(exe, path.join(run, "manager"));
const { id } = await call("register", { root });
const rpc = (op, args = {}) => call(op, { id, ...args });
const uid = () => randomUUID().replaceAll("-", "");
const poll = async (fn, msg) => {
  const end = Date.now() + 180000;
  while (Date.now() < end) {
    const v = await fn();
    if (v) return v;
    await sleep(250);
  }
  throw Error(msg);
};
const start = async () => {
  await rpc("start", {
    java,
    jar: "fabric-server-launch.jar",
    requestId: uid(),
  });
  await poll(async () => {
    const s = await rpc("status");
    assert.notEqual(s.state, "failed");
    return s.state === "running" && (await rpc("onlinePointMode")).active;
  }, "no live handshake");
};
const command = async (op) => {
  await fs.writeFile(path.join(box, "next"), op);
  await fs.rename(path.join(box, "next"), path.join(box, "op"));
  const p = path.join(box, "reply");
  const result = await poll(
    () =>
      fs.readFile(p, "utf8").catch((e) => {
        if (e.code !== "ENOENT") throw e;
      }),
    "no probe reply",
  );
  await fs.unlink(p);
  assert.notEqual(result, "error");
  return result;
};
const results = [];
async function assetBytes() {
  const hash = createHash("sha256");
  async function visit(rel) {
    for (const name of (await fs.readdir(path.join(root, rel))).sort()) {
      const p = path.join(rel, name),
        full = path.join(root, p);
      if ((await fs.lstat(full)).isDirectory()) await visit(p);
      else {
        hash.update(p);
        hash.update(await fs.readFile(full));
      }
    }
  }
  await visit("world/pokemon");
  await visit("config/beconomy/user");
  return hash.digest("hex");
}
try {
  await rpc("setOnlinePoints", { enabled: true, requestId: uid() });
  await rpc("savePreferences", {
    preferences: {
      ...(await rpc("preferences")),
      java,
      jar: "fabric-server-launch.jar",
      jvmArgs:
        '-Xmx3000M -XX:ActiveProcessorCount=4 "-javaagent:fixture-probe.jar=' +
        box +
        '"',
    },
  });
  await start();
  const witness = path.join(root, "world/asset-qa.txt");
  for (const op of ["seed", "move"]) {
    await fs.writeFile(witness, op);
    const state = await command(op);
    console.log(op, state);
    const row = await rpc("createOnlinePoint", { requestId: uid(), name: op });
    console.log(row.assetScope);
    assert.deepEqual(row.assetScope, {
      cobblemon: format,
      beconomy: "localJson",
    });
    assert.ok(row.ledgerSnapshot);
    results.push({ state, id: row.id });
  }
  const pokemon = results[0].state.match(
    /^\[([0-9a-f-]{36})\]\|\[\]\|10(?:\.0+)?$/,
  )?.[1];
  assert.ok(pokemon);
  assert.match(
    results[1].state,
    new RegExp("^\\[\\]\\|\\[" + pokemon + "\\]\\|55(?:\\.0+)?$"),
  );
  await stopQaServer(rpc);
  for (const row of results) {
    const copy = path.join(run, "copy-" + row.id);
    await rpc("restoreWorldPoint", {
      point: row.id,
      destination: copy,
      requestId: uid(),
    });
    assert.ok(
      (await fs.readdir(path.join(copy, "config/beconomy/user"))).length,
    );
    assert.deepEqual(await fs.readdir(path.join(copy, "config/beconomy")), [
      "user",
    ]);
    await rpc("applyWorldPoint", { requestId: uid(), point: row.id });
    await start();
    assert.equal(await command("read"), row.state);
    await stopQaServer(rpc);
  }
  const apply = async (index, world, pokemon, balance) =>
    rpc("applyWorldPoint", {
      point: results[index].id,
      requestId: uid(),
      restoreParts: { world, pokemon, balance },
      reviewedAssetSettings: await rpc("worldPointAssetSettings"),
    });
  // Begin at B. Rewind only the Pokemon, then only the balance, then the map
  // alone. Independent marker and real mod API reads catch scope leakage.
  await apply(0, false, true, false);
  assert.equal(await fs.readFile(witness, "utf8"), "move");
  await start();
  assert.equal(
    await command("read"),
    results[0].state.replace(/10(?:\.0+)?$/, "55"),
  );
  await stopQaServer(rpc);
  await apply(0, false, false, true);
  assert.equal(await fs.readFile(witness, "utf8"), "move");
  await start();
  assert.equal(await command("read"), results[0].state);
  await stopQaServer(rpc);
  const preserved = await assetBytes();
  await apply(1, true, false, false);
  assert.equal(await assetBytes(), preserved);
  assert.equal(await fs.readFile(witness, "utf8"), "move");
  await apply(0, true, false, false);
  assert.equal(await fs.readFile(witness, "utf8"), "seed");
  await start();
  assert.equal(await command("read"), results[0].state);
  await stopQaServer(rpc);
  await fs.writeFile(path.join(run, "result.json"), JSON.stringify(results));
  console.log("PASS same Pokemon UUID and ledger read back at both points");
} finally {
  await stopQaServer(rpc);
}
