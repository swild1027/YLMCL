import assert from "node:assert/strict";
import { playerReplay } from "./player-replay.mjs";

const { app, call, click, wait, player, controls, shot } = await playerReplay("task-history");
const rows = list => list.filter(c => c.label?.startsWith("查看任务："));
const find = async text => {
  await click("search-download-history");
  await call("press", { key: "ctrl-a" });
  await call("type", { text });
};
const shown = c => c.id === "older-tasks" || c.id === "newer-tasks";
try {
  const selected = (await player()).selected;
  await click("download-tasks");
  await wait("older-tasks");
  const first = await shot("01-history");
  assert(rows(first).length > 0 && rows(first).length <= 12);
  assert(rows(first).some(c => c.label.includes("失败")));
  assert(!rows(first).some(c => c.label.includes("白桦林远征")));
  await click("older-tasks");
  await wait("newer-tasks");
  const older = await shot("02-older");
  assert(rows(older).some(c => c.label.includes("白桦林远征")));
  assert(older.find(c=>c.id === "older-tasks").disabled);
  await click("newer-tasks");
  await wait("older-tasks");
  await click("history-attention");
  const failed = await shot("03-attention");
  assert.equal(rows(failed).length, 1);
  assert(!failed.some(shown));
  await click(rows(failed)[0].id);
  await wait("task-problem-heading");
  await wait("task-quick-feedback");
  await shot("03-quick");
  await click("task-report");
  await wait("report-github");
  await wait("save-report");
  await shot("03-feedback");
  await click("report-done");
  await call("wait_for",{target:{by:"id",id:"report-done"}, absent:true,timeout_ms:5000});
  await click("back-to-tasks");
  await wait("history-attention");
  assert.deepEqual(rows(await controls()).map(c=>c.id), rows(failed).map(c=>c.id));

  await click("history-complete");
  await wait("older-tasks");
  await find("白桦林");
  const found = await shot("04-names");
  assert.equal(rows(found).length, 2);
  assert(rows(found).every(c=>c.label.includes("白桦林") && c.label.includes("已完成")));
  assert(!found.some(shown));
  const game = rows(found).find(c=>c.label.includes("白桦林远征"));
  await click(game.id);
  await wait("task-title");
  assert((await controls()).some(c=>c.id==="task-title" && c.label.includes("白桦林远征")));
  await click("back-to-tasks");
  await wait(game.id);
  assert.equal(rows(await controls()).length, 2);
  await find("找不到的游戏");
  await wait("reset-download-history");
  const empty = await shot("05-empty");
  assert.equal(rows(empty).length, 0);
  await click("reset-download-history");
  await wait("older-tasks");
  assert.equal((await player()).selected, selected);
  assert(rows(await controls()).some(c => c.label.includes("失败")));
  console.log("PASS: pages, failed only, search by current game name across pages, detail and back, reset, home selection");
} catch (error) {
  const list = await shot("error").catch(()=>[]);
  console.error(list.filter(c=>c.id?.includes("history")||c.id?.includes("task")).slice(0,18)
    .map(c=>[c.id,c.label,c.disabled]));
  throw error;
} finally {
  await app.close();
}
