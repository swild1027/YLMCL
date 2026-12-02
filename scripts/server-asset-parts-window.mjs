import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { randomUUID } from "node:crypto";

export async function checkAssetParts({
  inFrame,
  invoke,
  poll,
  capture,
  dir,
  viewport,
}) {
  const root = path.join(dir, "宝可梦社区服"),
    files = [
      "world/level.dat",
      "world/pokemon/pcstore/member.dat",
      "config/beconomy/user/00000000-0000-0000-0000-000000000001.json",
    ];
  async function put(rel, value) {
    const p = path.join(root, rel);
    await fs.mkdir(path.dirname(p), { recursive: true });
    await fs.writeFile(p, value);
  }
  await put("config/cobblemon/main.json", '{"storageFormat":"nbt"}');
  await put(
    "config/beconomy/config.json",
    '{"localSave":true,"databaseSave":false}',
  );
  for (const file of files)
    await put(file, file.endsWith(".json") ? '{"coins":10}' : "before");
  let id;
  const op = (op, args = {}) =>
    invoke("suite_request", { request: { id, op, ...args } });
  id = (await op("register", { root })).id;
  const point = await op("createWorldPoint", {
    name: "交易前",
    requestId: randomUUID().replaceAll("-", ""),
  });
  for (const file of files)
    await put(file, file.endsWith(".json") ? '{"coins":55}' : "after");
  await inFrame(
    `(async()=>{await listServers(${JSON.stringify(id)});await show("points")})()`,
  );
  const click = (label) =>
    poll(
      () =>
        inFrame(
          `(()=>{let b=[...document.querySelectorAll("button")].find(n=>!n.disabled&&n.getClientRects().length&&n.textContent===${JSON.stringify(label)});if(!b)return false;b.click();return true})()`,
        ),
      label,
    );
  await click("回到这个时间点…");
  await poll(
    () => inFrame('!!document.querySelector("dialog[open] .point-range-link")'),
    "secondary entry",
  );
  assert.equal(
    await inFrame(
      'document.querySelector(".point-range-fields").getClientRects().length',
    ),
    0,
  );
  await capture("默认恢复确认");
  await click("调整恢复范围…");
  for (const key of ["world", "pokemon", "balance"])
    await inFrame(
      `document.querySelector('dialog [data-part="${key}"]').click();void 0`,
    );
  assert.equal(
    await inFrame(
      '[...document.querySelectorAll("dialog button")].find(b=>b.textContent==="确认局部恢复").disabled',
    ),
    true,
  );
  await inFrame(
    "document.querySelector('dialog [data-part=\"balance\"]').click();void 0",
  );
  await viewport(900);
  await capture("只恢复余额");
  await click("收起恢复范围");
  assert.ok(
    await inFrame(
      'document.querySelector("dialog p").textContent.includes("本次仅恢复：余额")',
    ),
  );
  await click("调整恢复范围…");
  await viewport(390);
  await poll(
    () =>
      inFrame(
        'innerWidth===390 && document.querySelector("dialog").scrollWidth<=document.querySelector("dialog").clientWidth',
      ),
    "narrow dialog",
  );
  await capture("局部恢复窄窗");
  await click("确认局部恢复");
  await poll(
    () =>
      inFrame(
        '!document.querySelector("dialog[open]") && document.querySelector("#notice").textContent.includes("已恢复余额")',
      ),
    "transaction complete",
  );
  await poll(
    async () =>
      (await fs.readFile(path.join(root, files[2]), "utf8")) === '{"coins":10}',
    "balance restored",
  );
  assert.equal(await fs.readFile(path.join(root, files[0]), "utf8"), "after");
  assert.equal(await fs.readFile(path.join(root, files[1]), "utf8"), "after");
  assert.equal((await op("worldPoints")).points.length, 2);
  await put(
    "config/beconomy/config.json",
    '{"databaseSave":true,"localSave":false,"database":{"type":"mysql"}}',
  );
  await inFrame(
    `(async()=>{await show("points");document.querySelector('[data-id="${point.id}"]').click()})()`,
  );
  await click("回到这个时间点…");
  await click("调整恢复范围…");
  assert.equal(
    await inFrame(
      "document.querySelector('dialog [data-part=\"balance\"]')===null",
    ),
    true,
  );
  await click("取消");
  await put(
    "config/beconomy/config.json",
    '{"localSave":true,"databaseSave":false}',
  );
  await inFrame('show("points")');
  console.log(
    "PASS native secondary picker, empty selection, balance-only restore, storage drift",
  );
}
