import assert from "node:assert/strict";

// Hold only the two outgoing catalog operations inside the isolated test iframe.
// Intercepting window messages after the real host listener is installed can
// accidentally dispatch a live request as well as the held fixture response.
function holdSearches() {
  const requests = [];
  let paperReads = 0;
  const original = window.rpc;
  window.rpc = (op, args) => {
    if (op === "paperVersions") {
      ++paperReads;
      return Promise.reject(Error("测试中的离线 Paper 目录"));
    }
    if (op !== "packSearch") return original(op, args);
    return new Promise((resolve, reject) => requests.push({
      input: args.input,
      reply: ({value, error}) => error ? reject(Error(error)) : resolve(value),
    }));
  };
  window.catalogProbe = {
    requests, get paperReads() { return paperReads; },
    close() { window.rpc = original; },
  };
}

export async function checkCatalogNavigation({ inFrame, poll }) {
  await inFrame(`(${holdSearches})()`);
  const click = (label) =>
    inFrame(`(() => {
    const b = [...document.querySelectorAll("button")].find(b => !b.disabled && b.textContent.includes(${JSON.stringify(label)}));
    if (!b) return false;
    b.click(); return true;
  })()`);
  const expectClick = async (label) =>
    assert.equal(await click(label), true, label);
  const waitCount = (count) =>
    poll(
      () => inFrame(`catalogProbe.requests.length >= ${count}`),
      "catalog request " + count,
    );
  const reply = (index, payload) =>
    inFrame(`(()=>{const r=catalogProbe.requests[${index}],p=${JSON.stringify(payload)};
      for(const item of p.value?.items??[])Object.assign(item,{project_id:item.title,source_id:r.input.source});
      r.reply(p)})()`);
  const result = (title, offset = 0, has_more = false) => ({
    value: { items: [{ title }], page: { offset, limit: 18, has_more } },
  });
  const rows = () =>
    inFrame(
      "[...document.querySelectorAll('.catalog-row strong')].map(e=>e.textContent)",
    );
  // A round trip to the same iframe orders assertions after any released stale reply.
  const settle = () =>
    inFrame(
      "new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))))",
    );
  try {
    await expectClick("新建服务端");
    await expectClick("社区整合包");
    await waitCount(2);
    await expectClick("Paper");
    assert.ok(
      await inFrame("document.body.innerText.includes('选择 Paper 版本')"),
    );
    assert.equal(await inFrame("catalogProbe.paperReads"), 1);
    await expectClick("返回我的服务器");
    assert.equal(
      await inFrame("document.querySelector('h1').textContent"),
      "我的服务器",
    );
    await expectClick("新建服务端");
    await expectClick("社区整合包");
    await inFrame(`const picker = document.querySelector(".pack-search select");
      picker.value="curseforge-v1"; picker.dispatchEvent(new Event("change")); void 0`);
    await waitCount(3);
    await inFrame(
      "document.querySelector('.pack-search input').value = 'second';void 0",
    );
    await expectClick("搜索");
    await expectClick("搜索");
    await waitCount(4);
    assert.deepEqual(
      await inFrame(
        "catalogProbe.requests.map(r=>[r.input.source,r.input.search])",
      ),
      [
        ["modrinth-v2", ""],
        ["curseforge-v1", ""],
        ["curseforge-v1", ""],
        ["curseforge-v1", "second"],
      ],
    );
    await reply(3, result("最新结果", 0, true));
    await poll(
      async () => (await rows())?.[0] === "最新结果",
      "latest search rendered",
    );
    await reply(2, { error: "旧单源错误" });
    await reply(1, { error: "过期错误" });
    await reply(0, result("过期结果"));
    await settle();
    assert.deepEqual(await rows(), ["最新结果"]);
    assert.equal(
      await inFrame("document.querySelector('[role=status]').textContent"),
      "",
    );
    await inFrame(
      "document.querySelector('.pack-search input').value = '未提交';void 0",
    );
    await expectClick("加载更多整合包");
    await waitCount(5);
    const input = await inFrame("catalogProbe.requests[4].input");
    assert.equal(input.search, "second");
    assert.equal(input.page.offset, 18);
    await reply(4, { error: "暂时失败" });
    await poll(
      () =>
        inFrame(
          "document.querySelector('[role=alert]')?.textContent.includes('暂时失败')",
        ),
      "retry available",
    );
    await expectClick("重试");
    await waitCount(6);
    assert.deepEqual(await inFrame("catalogProbe.requests[5].input"), input);
    await reply(5, result("下一页", 18));
    await settle();
    assert.deepEqual(await rows(), ["最新结果", "下一页"]);
    await expectClick("搜索");
    await waitCount(7);
    await expectClick("返回我的服务器");
    await reply(6, { error: "离开后的错误" });
    await settle();
    assert.equal(
      await inFrame("document.querySelector('h1').textContent"),
      "我的服务器",
    );
    assert.equal(
      await inFrame("document.querySelector('#notice').textContent"),
      "",
    );
    console.log(
      "PASS in-flight catalog navigation, source changes, stale replies, coalesced search and pagination retry",
    );
  } finally {
    await inFrame("catalogProbe.close();delete window.catalogProbe");
  }
}
