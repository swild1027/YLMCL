// The test server JARs below only contain metadata. They cannot start a JVM.
// Only the verified, signed suite asset may enter this fixture's draft.
import assert from "node:assert/strict";
import { mkdir, copyFile, writeFile, readdir, readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
import { zip } from "./sample-zip.mjs";
import { withTestWindow } from "../window-fixture.mjs";

const [binary, out] = process.argv.slice(2);
const qa = process.env.YLMCL_OPERATOR_QA_ROOT;
assert(binary && out && qa && process.env.YLMCL_OPERATOR_QA_SUITE && process.env.YLMCL_COMPAT_JDK);
const output = resolve(out);
await mkdir(output);
const modes = ["paper", "old", "custom"];
for (const mode of modes) {
  const target = join(output, mode);
  await mkdir(target);
  await withTestWindow(target, async (work) => {
    const data = join(work, "data");
    await mkdir(data);
    process.env.APPDATA = process.env.TMP = process.env.TEMP = data;
    process.env.YLMCL_OPERATOR_QA_ROOT = data;
    process.env.YLMCL_REPLAY_OPERATOR = "local";
    process.env.YLMCL_REPLAY_STATIC_ART = "1";
    const main = mode === "custom" ? "fixture.Unspecified" : "io.papermc.paperclip.Main";
    await writeFile(
      join(data, "join-witness-server.jar"),
      zip({
        "META-INF/MANIFEST.MF": "Manifest-Version: 1.0\r\nMain-Class: " + main + "\r\n\r\n",
        "version.json": JSON.stringify({ id: mode === "old" ? "1.20.4" : "1.21.4" }),
      }),
    );
    await copyFile(join(qa, "join-witness-client.jar"), join(data, "join-witness-client.jar"));
    const app = await startReplay({ binary, profile: "operator", output: join(target, "trace") });
    const send = async (op, args = {}) => {
      const r = await app.send({ op, ...args });
      assert(r.ok, r.error);
      return r.result;
    };
    const id = (id) => ({ by: "id", id });
    const wait = (key) => send("wait_for", { target: id(key), timeout_ms: 5000 });
    const pause = (ms) => send("pause", { ms });
    const click = async (key) => {
      await wait(key);
      await pause(190);
      await send("click", { target: id(key) });
    };
    const controls = async () => (await send("inspect", { limit: 180 })).elements;
    const find = async (key) => (await controls()).find((e) => e.id === key);
    const capture = async (name) => {
      await pause(340);
      const snap = await send("screenshot");
      await copyFile(snap.path, join(target, name + ".png"));
    };
    try {
      await send("resize", { width: 1160, height: 880 });
      await wait("power");
      await click("players");
      await click("permission-bridge");
      await wait("permission-setup-result");
      await capture("01-review");
      const reason = (await find("permission-setup-result")).label;
      if (mode === "old") {
        assert(reason.includes("1.21") && reason.includes("1.20.4"));
        assert(!(await find("permission-bridge-stage")));
        return;
      }
      assert((await find("permission-requirements")).label.includes("缺少 LuckPerms"));
      if (mode === "custom") {
        assert(reason.includes("自定义核心"));
        assert(await find("permission-bridge-stage"));
        return;
      }
      const roots = (await readdir(data)).filter((n) => n.startsWith("ylmcl-qa-worlds-"));
      assert.equal(roots.length, 1);
      const plugins = join(data, roots[0], "云杉港 · 联跑样本", "plugins");
      await mkdir(plugins, { recursive: true });
      await writeFile(
        join(plugins, "LP-fixture.jar"),
        zip({ "plugin.yml": "name: LuckPerms\nversion: '0'\n" }),
        { flag: "wx" },
      );
      // The old approval has no knowledge of the new on-disk dependency.
      await click("permission-bridge-stage");
      await wait("permission-stage-receipt");
      assert((await find("permission-stage-receipt")).label.includes("重新核对"));
      await capture("02-stale");
      await click("refresh-permission-setup");
      await wait("permission-requirements");
      assert((await find("permission-requirements")).label.includes("已找到 LuckPerms 文件"));
      await capture("03-file");
      await click("permission-bridge-stage");
      await wait("permission-stage-receipt");
      assert((await find("permission-stage-receipt")).label.includes("尚未安装"));
      await click("refresh-permission-setup");
      await wait("permission-setup-result");
      assert((await find("permission-setup-result")).label.includes("已在维护草稿"));
      assert(!(await find("permission-bridge-stage")));
      await assert.rejects(readFile(join(plugins, "YlmclPermissions.jar")), { code: "ENOENT" });
      await capture("04-draft");
    } catch (e) {
      try {
        await capture("error");
        console.log(
          (await controls())
            .map((x) => x.id)
            .join(",")
            .slice(-540),
        );
      } catch {}
      throw e;
    } finally {
      await app.close();
    }
  });
}
console.log(
  "PASS Paper API compatibility, custom core, missing and changed LuckPerms evidence, signed draft only",
);
