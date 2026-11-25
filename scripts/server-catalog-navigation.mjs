import assert from "node:assert/strict";

// Hold replies at the host boundary so every click below happens in a known order.
function holdSearches() {
  const requests = [];
  let paperReads = 0;
  function receive(event) {
    const { channel, request, serial } = event.data ?? {};
    if (
      event.source !== document.querySelector("iframe")?.contentWindow ||
      channel !== "ylmcl.suite"
    )
      return;
    if (request?.op === "paperVersions") {
      // An offline navigation test must not leave a live manager request in flight.
      event.stopImmediatePropagation();
      paperReads += 1;
      event.source.postMessage({ serial, error: "测试中的离线 Paper 目录" }, "*");
      return;
    }
    if (request?.op !== "packSearch") return;
    event.stopImmediatePropagation();
    requests.push({
      input: request.input,
      reply: (value) => event.source.postMessage({ serial, ...value }, "*"),
    });
  }
  window.addEventListener("message", receive, true);
  window.catalogProbe = {
    requests,
    get paperReads() {
      return paperReads;
    },
    close() {
      window.removeEventListener("message", receive, true);
    },
  };
}

export async function checkCatalogNavigation({ run, inFrame, poll }) {
  await run(`(${holdSearches})()`);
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
      () => run(`catalogProbe.requests.length >= ${count}`),
      "catalog request " + count,
    );
  const reply = (index, payload) =>
    run(`catalogProbe.requests[${index}].reply(${JSON.stringify(payload)})`);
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
    await waitCount(1);
    await expectClick("Paper");
    assert.ok(
      await inFrame("document.body.innerText.includes('选择 Paper 版本')"),
    );
    assert.equal(await run("catalogProbe.paperReads"), 1);
    await expectClick("返回我的服务器");
    assert.equal(
      await inFrame("document.querySelector('h1').textContent"),
      "我的服务器",
    );
    await expectClick("新建服务端");
    await expectClick("社区整合包");
    await inFrame(`const picker = document.querySelector(".pack-search select");
      picker.value="curseforge-v1"; picker.dispatchEvent(new Event("change")); void 0`);
    await waitCount(2);
    await inFrame(
      "document.querySelector('.pack-search input').value = 'second';void 0",
    );
    await expectClick("搜索");
    await expectClick("搜索");
    await waitCount(3);
    assert.deepEqual(
      await run(
        "catalogProbe.requests.map(r=>[r.input.source,r.input.search])",
      ),
      [
        ["modrinth-v2", ""],
        ["curseforge-v1", ""],
        ["curseforge-v1", "second"],
      ],
    );
    await reply(2, result("最新结果", 0, true));
    await poll(
      async () => (await rows())?.[0] === "最新结果",
      "latest search rendered",
    );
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
    await waitCount(4);
    const input = await run("catalogProbe.requests[3].input");
    assert.equal(input.search, "second");
    assert.equal(input.page.offset, 18);
    await reply(3, { error: "暂时失败" });
    await poll(
      () =>
        inFrame(
          "document.querySelector('[role=status]').textContent === '暂时失败'",
        ),
      "retry available",
    );
    await expectClick("重试加载");
    await waitCount(5);
    assert.deepEqual(await run("catalogProbe.requests[4].input"), input);
    await reply(4, result("下一页", 18));
    await settle();
    assert.deepEqual(await rows(), ["最新结果", "下一页"]);
    await expectClick("搜索");
    await waitCount(6);
    await expectClick("返回我的服务器");
    await reply(5, { error: "离开后的错误" });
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
    await run("catalogProbe.close();delete window.catalogProbe");
  }
}
