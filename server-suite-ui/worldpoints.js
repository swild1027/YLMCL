async function renderPanelBackups(view, current) {
  const id = current.id,
    native = current.provider === "pterodactyl";
  const panel = group(view, native ? "翼龙原生备份" : "MCSManager 存档归档");
  panel.append(
    el(
      "p",
      native
        ? "任务由面板执行并占用面板配额。本机不下载整服，也不对远端备份做分块去重。"
        : "远端将所选目录压缩为 ZIP，不是分块回退点。只在面板报告停服时提交；归档期间请保持停服。ZIP 可见不代表内容已验证。",
    ),
  );
  const statusLine = el("p");
  statusLine.setAttribute("role", "status");
  const chooser = el("div"),
    actions = el("div", null, "row"),
    body = el("div");
  panel.append(chooser, actions, statusLine, body);
  let page = 1,
    seq = 0,
    working = false,
    optionsPage = 1;
  const chosen = new Set();
  async function folders() {
    const result = await rpc("panelBackupList", {
      id,
      folders: true,
      page: optionsPage,
    });
    if (!view.isConnected) return;
    if (optionsPage === 1) {
      chooser.replaceChildren(el("h3", "选择存档目录"));
      chosen.clear();
    }
    for (const item of result.rows) {
      const label = el("label", null, "toggle"),
        check = el("input");
      check.type = "checkbox";
      check.value = item.name;
      check.onchange = () =>
        check.checked ? chosen.add(item.name) : chosen.delete(item.name);
      label.append(check, document.createTextNode(item.name));
      chooser.append(label);
    }
    if (result.hasNext) {
      const b = taskButton("更多目录", async () => {
        optionsPage++;
        try {
          await folders();
          b.remove();
        } catch (e) {
          optionsPage--;
          throw e;
        }
      });
      chooser.append(b);
    }
  }
  let formLoaded = false,
    requested = "";
  async function load() {
    const turn = ++seq;
    clearTimeout(dashboardTimer);
    const v = await rpc("panelBackupList", { id, page });
    const included = v.rows.find((r) => r.id === requested);
    if (native && requested && !included) {
      const receipt = await rpc("panelBackupReceipt", {
        id,
        backupId: requested,
      });
      v.rows.unshift(receipt);
    }
    if (turn !== seq || !view.isConnected) return;
    actions.replaceChildren();
    body.replaceChildren();
    if (!native && v.canCreate && !formLoaded) {
      await folders();
      if (turn !== seq || !view.isConnected) return;
      formLoaded = true;
    }
    chooser.hidden = native || !v.canCreate;
    const refresh = taskButton("刷新清单", load);
    actions.append(refresh);
    if (v.canCreate) {
      actions.prepend(
        button(
          native ? "创建面板备份" : "提交停服 ZIP 归档",
          async () => {
            if (working) return;
            if (!native && !chosen.size)
              throw Error("请先选择要归档的世界目录。");
            working = true;
            try {
              const result = await rpc("panelCreateBackup", {
                id,
                ...(native
                  ? {
                      name:
                        current.name +
                        " · " +
                        new Date().toLocaleString("zh-CN", { hour12: false }),
                    }
                  : {}),
                folders: [...chosen],
                requestId: intent(),
              });
              if (!view.isConnected) return;
              requested = result.id;
              statusLine.textContent =
                (native ? "面板已接受 · " : "归档请求已接受 · ") +
                result.name +
                "。完成情况以面板清单为准。";
              page = 1;
              await load();
            } finally {
              working = false;
            }
          },
          true,
          native ? "让翼龙面板创建一份备份，占用面板的备份配额，不会下载到本机。"
            : "让面板把选中的世界目录打成 ZIP。先保存并停服；这不是整台服务器的备份。",
        ),
      );
    } else {
      body.append(
        el(
          "p",
          !current.backupWrite
            ? "这条连接只查看备份。需要创建时，在运行页的管理连接中单独授权。"
            : native
              ? "当前权限或剩余备份配额不足，不能创建新备份。"
              : "面板尚未确认实例已停服，不能提交 ZIP。",
        ),
      );
    }
    if (native && v.limit != null)
      body.append(
        el("p", "面板配额：" + (v.total ?? "未知") + " / " + v.limit),
      );
    if (!v.rows.length)
      body.append(
        el(
          "p",
          native
            ? "这一页没有面板备份。"
            : "未在实例根目录看到 YLMCL 提交的归档。",
        ),
      );
    for (const item of v.rows) {
      const state = {
        pending: "进行中",
        complete: "面板报告已完成",
        failed: "面板报告失败",
        visible: "ZIP 文件可见 · 内容未校验",
      }[item.state];
      const whenSeen = item.time && new Date(item.time);
      const displayed =
        whenSeen && !Number.isNaN(whenSeen.valueOf())
          ? whenSeen.toLocaleString("zh-CN", { hour12: false })
          : item.time;
      const line = entry(
        body,
        item.name || item.id,
        [state, displayed, SuiteViews.backupSize(item.bytes)].filter(Boolean).join(" · "),
      );
      if ((item.id || item.name) === requested) {
        line.dataset.receipt = "true";
        if (native && item.state !== "pending")
          statusLine.textContent = "本次备份 · " + state + "。";
      }
    }
    if (page > 1)
      actions.append(
        taskButton("上一页", async () => {
          page--;
          await load();
        }),
      );
    if (v.hasNext)
      actions.append(
        taskButton("下一页", async () => {
          page++;
          await load();
        }),
      );
    if (native && v.rows.some((r) => r.state === "pending"))
      dashboardTimer = setTimeout(() => {
        if (view.isConnected && !working)
          load().catch((e) => {
            if (view.isConnected) statusLine.textContent = e.message;
          });
      }, 3500);
  }
  try {
    await load();
  } catch (e) {
    if (view.isConnected) {
      statusLine.textContent = e.message;
      actions.replaceChildren(taskButton("重试读取", load));
    }
  }
}
