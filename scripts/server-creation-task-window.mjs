// Explicit online acceptance in a new, isolated profile. Never launch a game JVM.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { createHash } from "node:crypto";

export async function checkCreationTask({
  inFrame,
  invoke,
  poll,
  capture,
  data,
}) {
  const call = (op, args = {}) =>
    invoke("suite_request", { request: { op, ...args } });
  const click = (label) =>
    poll(
      () =>
        inFrame(
          `(()=>{const b=[...document.querySelectorAll("button")].find(e=>e.textContent.trim()===${JSON.stringify(label)}&&!e.disabled&&e.getClientRects().length);if(b)b.click();return !!b})()`,
        ),
      label,
      500,
    );
  const state = async () => (await call("creationList"))[0];
  const waitState = async (test, label, attempts = 500) => {
    let row;
    for (let i = 0; i < attempts; i++) {
      row = await state();
      if (row && test(row)) return row;
      if (row?.status === "failed") throw Error(label + ": " + row.error);
      await new Promise((r) => setTimeout(r, 200));
    }
    throw Error(label + " " + JSON.stringify(row));
  };
  if (process.env.YLMCL_CREATION_TEST_JAVA)
    await invoke("add_java", { path: process.env.YLMCL_CREATION_TEST_JAVA });
  await inFrame('show("create","Vanilla");void 0');
  await poll(
    () =>
      inFrame(
        '!![...document.querySelectorAll("#content select")].find(s=>[...s.options].some(o=>o.value==="1.20.1"))',
      ),
    "official release list",
    600,
  );
  await inFrame(
    '(()=>{const s=[...document.querySelectorAll("#content select")].find(s=>[...s.options].some(o=>o.value==="1.20.1"));s.value="1.20.1";s.dispatchEvent(new Event("change"));document.querySelector("#content input[type=checkbox]").click()})()',
  );
  await click("下载并创建");
  const first = await waitState(
    (t) => t.phase === "core" && t.bytes?.[0] > 0 && t.bytes[0] < t.bytes[1],
    "partial core transfer",
  );
  await click("暂停下载");
  await waitState((t) => t.status === "paused", "paused");
  await inFrame('show("servers");void 0');
  await click("查看建服任务");
  await poll(
    () =>
      inFrame(
        'document.querySelector(".build-entry")?.innerText.includes("下载已暂停")',
      ),
    "reattached after navigation",
  );
  await capture("离页后查看暂停的任务");
  const paused = await state();
  await click("继续下载");
  await waitState(
    (t) => t.status === "running" && t.bytes?.[0] > paused.bytes[0],
    "network progress after resume",
  );
  await click("暂停下载");
  await waitState((t) => t.status === "paused", "paused again");
  await click("停止创建");
  await waitState((t) => t.status === "stopped", "stopped after pause");
  assert.equal((await call("list")).length, 0);
  const dest = path.join(
    data,
    "server-suite",
    "instances",
    "server-" + first.id,
  );
  await assert.rejects(fs.stat(dest), { code: "ENOENT" });
  await click("继续创建");
  const done = await waitState(
    (t) => t.status === "done",
    "registered server",
    3600,
  );
  assert.equal(done.attempt, 2);
  assert.equal(done.id, first.id);
  assert.equal((await call("list")).length, 1);
  assert.equal(
    (await fs.readFile(path.join(dest, "eula.txt"), "utf8")).trim(),
    "eula=true",
  );
  const sha = createHash("sha1")
    .update(await fs.readFile(path.join(dest, "server.jar")))
    .digest("hex");
  await fs.access(
    path.join(data, "server-suite", "creation-tasks", "cache", sha + ".blob"),
  );
  await poll(
    () =>
      inFrame(
        'document.querySelector(".build-entry")?.innerText.includes("管理这台服务器")',
      ),
    "ready for management",
  );
  await poll(
    () =>
      inFrame(
        '[...document.querySelector("#server").options].some(o=>o.value===' +
          JSON.stringify(done.result.id) +
          ') && document.querySelector("#server").selectedOptions[0]?.textContent !== "尚未接入"',
      ),
    "picker reflects registration on the same page",
  );
  await capture("建服完成");
  await click("管理这台服务器");
  await poll(
    () => inFrame('document.body.dataset.page==="overview"'),
    "normal server overview",
  );
  assert.equal((await call("status", { id: done.result.id })).state, "stopped");
  console.log(
    "PASS real Vanilla create → pause → leave/return → stop with no instance → retry same ID → verified JAR and one registered, stopped server",
    sha,
  );
}
