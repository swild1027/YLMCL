// Each input is a prepared, local QA distribution; do not execute the source directory.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import net from "node:net";
import { randomUUID } from "node:crypto";
import { setTimeout as sleep } from "node:timers/promises";
import { managerRpc } from "../../server-adapters/forge-1.20.1/preview.mjs";
import { stopQaServer } from "./stop-server.mjs";
const [scratch, exe, matrix, eula, ...names] = process.argv.slice(2);
for (const p of [scratch, exe, matrix, eula]) assert.ok(path.isAbsolute(p));
assert.equal((await fs.readFile(eula, "utf8")).trim(), "eula=true");
const cases = JSON.parse(await fs.readFile(matrix, "utf8"));
const run = await fs.mkdtemp(path.join(scratch, "portable-"));
console.log(run);
const nonce = () => randomUUID().replaceAll("-", "");
async function until(check, msg, limit = 120000) {
  const end = Date.now() + limit;
  while (Date.now() < end) {
    const result = await check();
    if (result) return result;
    await sleep(150);
  }
  throw Error(msg);
}
async function one(name) {
  const c = cases[name],
    base = path.join(run, name);
  const rpc = managerRpc(exe, path.join(base, "manager"));
  let id;
  const op = (op, req = {}) => rpc(op, { id, ...req });
  async function boot(label, restore) {
    const root = path.join(base, label);
    await fs.mkdir(root, { recursive: true });
    await fs.copyFile(eula, path.join(root, "eula.txt"));
    // Paperclip and the Fabric launcher can extract or repair dependencies.
    // Never let a failed test modify the reference installation.
    await fs.cp(path.join(c.src, "libraries"), path.join(root, "libraries"), {
      recursive: true,
    });
    for (const folder of c.packFolders ?? []) {
      assert.ok(["mods", "config", "defaultconfigs", "kubejs", "datapacks",
        "configureddefaults", "moonlight-global-datapacks"].includes(folder));
      await fs.cp(path.join(c.src, folder), path.join(root, folder), {recursive: true});
    }
    if (c.type === "paper") {
      for (const f of ["versions", "cache", c.jar])
        await fs.cp(path.join(c.src, f), path.join(root, f), {
          recursive: true,
        });
    } else if (c.type === "forge") {
      await fs.writeFile(
        path.join(root, "run.bat"),
        "@echo off\r\njava @user_jvm_args.txt @" + c.args + " %*\r\npause\r\n",
      );
      await fs.writeFile(
        path.join(root, "user_jvm_args.txt"),
        "# isolated fixture\n",
      );
    } else
      for (const f of ["fabric-server-launch.jar", "server.jar"])
        await fs.copyFile(path.join(c.src, f), path.join(root, f));
    const seed = restore || c.seed;
    if (seed)
      for (const w of await fs.readdir(seed)) {
        assert.ok(
          (await fs.lstat(path.join(seed, w))).isDirectory() &&
            (await fs.lstat(path.join(seed, w, "level.dat"))).isFile(),
          "only world fixtures",
        );
        await assert.rejects(fs.lstat(path.join(root, w)), { code: "ENOENT" });
        await fs.cp(path.join(seed, w), path.join(root, w), {
          recursive: true,
        });
      }
    const sock = net.createServer();
    await new Promise((r) => sock.listen(0, "127.0.0.1", r));
    const port = sock.address().port;
    await new Promise((r) => sock.close(r));
    await fs.writeFile(
      path.join(root, "server.properties"),
      "server-ip=127.0.0.1\nserver-port=" +
        port +
        "\nenable-rcon=false\nenable-query=false\nmanagement-server-enabled=false\nonline-mode=false\nenforce-secure-profile=false\nview-distance=2\nsimulation-distance=3\nlevel-seed=1563\n",
    );
    const facts = await rpc("inspect", { root });
    assert.ok(
      facts.launchJar && !["Unknown", "Vanilla"].includes(facts.kind),
      JSON.stringify(facts),
    );
    id = (await rpc("register", { root })).id;
    const options = {
      java: c.java,
      jar: facts.launchJar,
      jvmArgs:
        (c.packFolders ? "-Xmx6G" : "-Xmx1400M") +
        " -XX:ActiveProcessorCount=3 -XX:+UseSerialGC -XX:TieredStopAtLevel=1",
    };
    await op("savePreferences", {
      preferences: { ...(await op("preferences")), ...options },
    });
    if (!restore)
      await op("setOnlinePoints", { enabled: true, requestId: nonce() });
    await op("start", {
      java: c.java,
      jar: facts.launchJar,
      requestId: nonce(),
    });
    await until(
      async () => {
        const s = await op("status");
        assert.notEqual(s.state, "failed");
        return s.state === "running";
      },
      name + " did not start",
      c.packFolders ? 420000 : 240000,
    );
    return root;
  }
  async function command(...commands) {
    const { cursor } = await op("logTail"),
      end = nonce();
    for (const line of [...commands, "say " + end])
      await op("command", { line });
    return until(async () => {
      const log = (await op("logTail", { cursor })).lines.join("\n");
      return log.includes(end) && log;
    }, name + " console round trip");
  }
  async function stop() {
    if (id) await stopQaServer(op);
  }
  const nether = "execute in minecraft:the_nether run ",
    pos = "0 80 0";
  const verify = async (before) => {
    const out = await command(
      "execute if block " +
        pos +
        (before ? " gold_block" : " iron_block") +
        " run say MAIN_MATCH",
      nether +
        "execute if block " +
        pos +
        (before ? " iron_block" : " gold_block") +
        " run say DIM_MATCH",
    );
    return out.includes("MAIN_MATCH") && out.includes("DIM_MATCH");
  };
  try {
    const live = await boot("server");
    const mode = await until(async () => {
      const m = await op("onlinePointMode");
      assert.ok(!m.problem, m.problem);
      return m.active && m;
    }, name + " no verified safe boundary");
    await command("forceload add 0 0", nether + "forceload add 0 0");
    await until(async () => {
      await command(
        "setblock " + pos + " gold_block",
        nether + "setblock " + pos + " iron_block",
      );
      return verify(true);
    }, name + " test markers");
    const objective = "qa" + nonce().slice(0,10);
    await command("scoreboard objectives add " + objective + " dummy",
      "scoreboard players set witness " + objective + " 41");
    const point = await op("createOnlinePoint", {
      requestId: nonce(),
      name: "试验点",
    });
    assert.equal(point.stagingRetained, false);
    await command(
      "setblock " + pos + " iron_block",
      nether + "setblock " + pos + " gold_block",
    );
    assert.ok(await verify(false));
    await command("scoreboard players set witness " + objective + " 42");
    if (process.env.YLMCL_QA_FAIL_SAVE === "1") {
      assert.equal(process.platform, "win32");
      const files = ["data/scoreboard.dat","data/minecraft/scoreboard.dat"]
        .map(f => path.join(live, "world", f));
      const board = await until(async () => {
        for (const f of files) if ((await fs.lstat(f).catch(() => null))?.isFile()) return f;
      }, "no saved scoreboard", 5000);
      const original = await fs.readFile(board);
      const previous = await fs.stat(board);
      try {
        await fs.chmod(board, 0o444);
        for (let i = 0; i < 2; i++) {
          await assert.rejects(op("createOnlinePoint", {
            requestId: nonce(), name: "must-not-publish",
          }), /游戏未能固定|未确认在线保存能力|停服/);
          assert.deepEqual(await fs.readFile(board), original);
          assert.deepEqual((await op("worldPoints")).points.map(p => p.id), [point.id]);
        }
      } finally {
        await fs.chmod(board, previous.mode);
      }
    }
    const dest = path.join(base, "restored");
    await op("restoreWorldPoint", {
      requestId: nonce(),
      point: point.id,
      destination: dest,
    });
    assert.equal((await op("status")).state, "running");
    assert.deepEqual(
      (await fs.readdir(dest)).sort(),
      Object.keys(point.worlds).sort(),
    );
    if (c.type === "paper")
      assert.ok(
        Object.keys(point.worlds).length >= 3,
        "expected split Paper worlds",
      );
    await stop();
    await boot("reopened", dest);
    await until(() => verify(true), name + " restored dimensions", 20000);
    const score = await command("execute if score witness " + objective + " matches 41 run say SCORE_MATCH");
    assert.ok(score.includes("SCORE_MATCH"), "restored scoreboard did not match the save");
    const result = {
      platform: mode.platform,
      point: point.id,
      worlds: Object.keys(point.worlds),
      fileCount: point.fileCount,
      reopened: true,
      saveFailureVeto: process.env.YLMCL_QA_FAIL_SAVE === "1",
    };
    await fs.writeFile(
      path.join(base, "result.json"),
      JSON.stringify(result, null, 2),
    );
    console.log("PASS", name, result.platform, result.worlds);
  } finally {
    await stop();
  }
}
const concurrency = process.env.YLMCL_QA_PARALLEL === "2" ? 2 : 1;
for (let i = 0; i < names.length; i += concurrency) {
  const results = await Promise.allSettled(
    names.slice(i, i + concurrency).map(one),
  );
  for (const [n, r] of results.entries())
    if (r.status === "rejected") {
      process.exitCode = 1;
      console.error("FAIL", names[i + n], r.reason);
    }
}
