import assert from "node:assert/strict";

// Delivered WebView and installed manager. All writes belong to the smoke test's disposable server.
export async function checkDuty({ inFrame, poll, capture, dir }) {
  const ready = async (expression, label) => poll(() => inFrame(expression), label);
  const click = async (label) => {
    const expr =
      '[...document.querySelectorAll("button,summary")].find(n=>n.textContent.trim()===' +
      JSON.stringify(label) +
      " && n.getClientRects().length && !n.disabled)";
    await ready("!!(" + expr + ")", label);
    await inFrame("(" + expr + ").click();void 0");
  };
  const fill = async (label, value) => {
    const expr =
      '[...document.querySelectorAll("label")].find(n=>n.firstChild?.textContent===' +
      JSON.stringify(label) +
      ' && n.getClientRects().length)?.querySelector("input,textarea")';
    await ready("!!(" + expr + ")", label);
    await inFrame(
      "(()=>{const f=" +
        expr +
        ";f.value=" +
        JSON.stringify(value) +
        ';f.dispatchEvent(new Event("input"));})()',
    );
  };
  await click("备份");
  await click("整服备份");
  await ready('!!document.querySelector(".backup-timeline button")', "selected snapshot");
  const backup = await inFrame(
    'document.querySelector(".backup-timeline button[aria-pressed=true]").dataset.id',
  );
  await click("世界书签");
  await fill("记住这一刻", "铁路通车");
  await inFrame(`(async()=>{
    const c=document.createElement("canvas");c.width=16;c.height=12;
    const g=c.getContext("2d");g.fillStyle="#4c8657";g.fillRect(0,0,16,12);
    const blob=await new Promise(r=>c.toBlob(r));
    const dt=new DataTransfer();dt.items.add(new File([blob],"铁路.png",{type:"image/png"}));
    document.querySelector('input[type=file]').files=dt.files;
    [...document.querySelectorAll("label")].find(l=>l.firstChild?.textContent==="关联备份").querySelector("select").value="selected";
  })()`);
  await click("保存世界书签");
  await click("铁路通车");
  await ready('document.querySelector(".bookmark-image")?.naturalWidth>0', "lazy bookmark image");
  const saved = await inFrame('rpc("notebook",{section:"bookmarks"}).then(v=>v.items[0])');
  assert.equal(saved.backupId, backup);
  assert.ok(saved.photo && saved.photo.length === 64);
  await click("核对备份材料");
  await click("逐文件校验");
  await ready('document.body.innerText.includes("文件指纹一致")', "file verification");
  await capture("duty-backup");
  await click("建立独立测试副本…");
  await click("准备停止的副本");
  await ready('document.body.innerText.includes("已准备，尚未启动")', "stopped trial");
  await click("添加交班待办");
  await fill("接下来要做什么", "下次接班先检查这份备份");
  await click("留下待办");
  await ready('document.querySelector("#notice").textContent.includes("已记入")', "todo receipt");
  await click("运行");
  await click("维护与交班");
  await ready('document.body.innerText.includes("下次接班先检查这份备份")', "scoped todo");
  await capture("duty-handoff");
  await click("查看这份备份");
  await ready(
    'document.querySelector(".backup-timeline button[aria-pressed=true]")?.dataset.id===' +
      JSON.stringify(backup),
    "original snapshot",
  );
  await click("运行");
  await click("维护与交班");
  await click("记下结果");
  await fill("具体做完了什么", "已核对文件指纹");
  await click("完成这件事");
  await ready('document.body.innerText.includes("已完成 · 已核对文件指纹")', "handoff complete");
  await click("预览交接说明");
  await ready('!!document.querySelector(".handoff-preview textarea")', "editable export");
  await fill("可删减交接正文", "只交给下一班的这一行");
  const dest = dir + "/duty-redacted.txt";
  await fill("交接说明的新文件路径（.txt）", dest);
  await click("导出交接说明");
  await ready('document.querySelector("#notice").textContent.includes("已保存到")', "approved export");
  const fs = await import("node:fs/promises");
  assert.equal(await fs.readFile(dest, "utf8"), "只交给下一班的这一行");
  await click("运行");
  await click("玩家");
  await fill("玩家名或 UUID", "TestPlayer");
  await fill("世界名", "world");
  await fill("权限项", "test.fly");
  await click("查询这项权限");
  await ready('!!document.querySelector(".duty-review h3")', "permission result");
  const observed = await inFrame('document.querySelector(".duty-review h3").textContent');
  assert.equal(observed, "未知 · test.fly", "Stopped server cannot report an undefined permission");
  await click("准备只读查询插件");
  const setup = await inFrame('rpc("permissionSetup")');
  await ready('document.body.innerText.includes("重新核对")', "permission prerequisites loaded");
  if (setup.canStage) {
    await click("加入插件草稿");
    await ready('document.body.innerText.includes("YlmclPermissions.jar")', "signed adapter staged");
    assert.ok(
      await inFrame(
        'rpc("pending").then(p=>p.changes.some(c=>c.name==="YlmclPermissions" && c.depends.includes("LuckPerms")))',
      ),
    );
  } else {
    assert.ok(await inFrame("document.body.innerText.includes(" + JSON.stringify(setup.reason) + ")"));
    assert.ok(
      !(await inFrame(
        '[...document.querySelectorAll("button")].some(b=>b.getClientRects().length && b.textContent==="加入插件草稿")',
      )),
    );
  }
  await click("运行");
  await ready('!!document.querySelector(".observations")', "return to dashboard");
  console.log(
    "PASS bookmark photo, chosen backup, verified files, stopped trial, linked handoff, redacted export, permission unknown and signed adapter staging",
  );
}
