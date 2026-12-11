async function renderMaintenance(view, lineage, reviewed, status) {
  const id = server;
  const [plan, prefs] = await Promise.all([rpc("pending"), rpc("preferences")]);
  if (!view.isConnected) return;
  const pending = plan.changes;
  const a = group(
    view,
    pending.length
      ? "准备执行 · " + pending.length + " 项改动"
      : "没有待执行的改动",
  );
  a.append(
    el(
      "p",
      pending.length
        ? "这些更改还没有写入服务器。可以逐项撤回，也可以先预览停服、备份和重启步骤。"
        : "去「模组插件」计划启停，或从下载中心添加扩展。只下载到本机的文件不会出现在这里。",
    ),
  );
  if (!pending.length)
    row(
      a,
      taskButton("管理已安装扩展", () => show("plugins")),
      taskButton("去下载中心", () => show("downloads")),
    );
  if (pending.length)
    addTodoAction(a, {
      kind: "draft",
      id: plan.revision,
      version: plan.revision,
    });
  for (const p of pending) {
    const item = entry(
      a,
      p.name,
      {
        config: "修改配置",
        install: "安装或更新插件",
        modInstall: "安装或更新模组",
        disable: "停用插件 · 保留文件与数据",
        enable: "重新启用插件",
        modDisable: "停用模组 · 保留文件",
        modEnable: "重新启用模组",
      }[p.kind] +
        " · " +
        p.target,
    );
    if (p.kind === "config") {
      const diff = inlineAction(
        item,
        "对照文件内容…",
        "比较原文件和准备写入的版本，先隐藏可能含有密钥的字段。",
      );
      diff.append(
        el("strong", "现在的文件"),
        el("pre", safeConfigPreview(p.before)),
        el("strong", "计划写入"),
        el("pre", safeConfigPreview(p.after)),
      );
      const full = inlineAction(
        diff,
        "只在本机显示完整原文…",
        "配置可能含有密码，分享截图前请收起。",
      );
      full.addEventListener("action-open", () => {
        if (!full.hidden && !full.childElementCount)
          full.append(el("pre", p.before), el("pre", p.after));
      });
    }
    item.append(
      button("撤回这项改动", async () => {
        await rpc("discard", { target: p.target, revision: plan.revision });
        if (view.isConnected) await show("maintenance");
      }),
    );
  }
  let readLaunch;
  if (pending.length) {
    const facts = await rpc("details", { id });
    if (!view.isConnected) return;
    const target = launchJar(facts, prefs);
    const hasLaunch = Boolean(prefs.java && target);
    const editor = inlineAction(
      a,
      hasLaunch ? "查看或调整本次启动设置…" : "补全启动设置…",
      "只影响本次维护后怎样启动，不会把这组值保存为全服默认值。",
    );
    editor.append(
      el(
        "p",
        "Java 是开服使用的运行环境，服务端入口是这台服原本使用的核心，不是刚下载的插件。",
      ),
    );
    const java = field(
      editor,
      "重启使用的 Java",
      "java",
      "java",
      prefs.java || "",
    );
    const core = field(
      editor,
      "服务端入口（JAR 或受管核心）",
      "launchJar",
      null,
      target,
    );
    if (!hasLaunch) {
      editor.previousElementSibling.click();
      editor.append(taskButton("去启动参数设置", () => show("startup")));
    }
    if (status.state === "running")
      a.append(
        el("p", "当前服正在运行。执行维护会断开玩家连接，建议先通知在线玩家。"),
      );
    else if (["stopped", "failed"].includes(status.state))
      a.append(
        el(
          "p",
          "当前服未运行。只想准备文件就留在清单里；确认执行维护后，服务器会启动。",
        ),
      );
    readLaunch = () => ({
      java: java.value,
      jar: core.value,
      revision: plan.revision,
      reviewedExternal: !!reviewed?.checked,
    });
    a.append(
      el(
        "p",
        "预览只检查文件和依赖。确认执行后才会正常停服、备份、应用改动并启动。",
      ),
    );
    row(a, maintenancePreview(a, readLaunch));
  }
  const [planTime, names] = await Promise.all([
    rpc("scheduleInfo"),
    rpc("templates"),
  ]);
  if (!view.isConnected) return;
  if (planTime || pending.length) {
    const timing = planTime
      ? group(view, "维护预约")
      : inlineAction(
          view,
          "预约稍后执行…",
          "按本机时间安排已核对的清单，不是定时备份。",
        );
    if (planTime) {
      const canCancel =
        planTime.state === "waiting" &&
        planTime.at > Math.floor(Date.now() / 1000) &&
        typeof planTime.request?.requestId === "string";
      const states = {
        waiting: canCancel ? "等待执行" : "等待执行回执",
        done: "已完成",
        failed: "失败",
      };
      entry(
        timing,
        new Date(planTime.at * 1000).toLocaleString(),
        planTime.error || states[planTime.state],
      );
      if (canCancel)
        timing.append(
          button("取消计划", async () => {
            await rpc("cancelSchedule", {
              scheduledRequest: planTime.request.requestId,
            });
            if (view.isConnected) await show("maintenance");
          }),
        );
    }
    if (readLaunch) {
      const atField = field(timing, "执行时间（本机时间）", "due");
      atField.type = "datetime-local";
      timing.append(
        el(
          "p",
          "电脑须保持开机。关闭窗口不会取消预约；错过五分钟就不会补做。更改这份清单后请重新预约。",
        ),
      );
      const review = el("div", null, "duty-review");
      timing.append(
        taskButton("预览预约…", async () => {
          const at = Math.floor(new Date(atField.value).valueOf() / 1000);
          if (!Number.isFinite(at) || at <= Date.now() / 1000)
            throw Error("请选择未来的本机日期和时间。");
          const input = readLaunch(),
            preview = await rpc("previewMaintenance", { id, ...input });
          if (!view.isConnected) return;
          review.replaceChildren(
            el(
              "strong",
              new Date(at * 1000).toLocaleString() + " · " + serverCaption(),
            ),
            el(
              "p",
              "届时将停服、备份、写入 " + pending.length + " 项改动并启动。",
            ),
            taskButton(
              "确认预约维护",
              async () => {
                if (
                  JSON.stringify(input) !== JSON.stringify(readLaunch()) ||
                  at !== Math.floor(new Date(atField.value).valueOf() / 1000)
                )
                  throw Error("时间或启动条件已更改，请重新预览。");
                await mutate("schedule", {
                  id,
                  at,
                  ...input,
                  settingsToken: preview.settingsToken,
                });
              },
              true,
            ),
          );
        }),
        review,
      );
    }
  }
  if (pending.length || names.length) {
    const tpl = inlineAction(
      view,
      "复用维护方案…",
      "把这组改动留到以后再用；载入方案只准备清单，不会开服或改文件。",
    );
    tpl.append(
      el(
        "p",
        "保存的是一组待执行改动，不是世界备份。载入时会重新核对文件是否仍适用。",
      ),
    );
    const name = field(tpl, "模板名称", "templateName");

    if (pending.length)
      tpl.append(
        button("保存当前草稿为模板", async () => {
          await rpc("saveTemplate", { name: name.value.trim() });
          if (view.isConnected) await show("maintenance");
        }),
      );
    for (const n of names)
      tpl.append(
        button("载入 " + n, async () => {
          await rpc("loadTemplate", { name: n });
          if (view.isConnected) await show("maintenance");
        }),
      );
  }
  if (lineage) {
    const panel = group(view, "提交到正式服维护");
    const target = field(
      panel,
      "单个插件或插件配置路径",
      "promoteTarget",
      null,
      "plugins/",
    );
    panel.append(
      button("加入正式服维护草稿", async () => {
        await rpc("promote", {
          id: lineage.source,
          cloneId: server,
          target: target.value,
          requestId: intent(),
        });
        note("已加入正式服的维护草稿");
      }),
    );
  }

  if (view.isConnected) {
    const target=openedTarget?.kind==="maintenance" && openedTarget.server===id ? openedTarget : null;
    await drawMaintenanceRecord(view,target?.id);
    if(target && openedTarget===target)openedTarget=undefined;
  }
}
