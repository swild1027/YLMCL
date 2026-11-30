const backupTrigger = {
  manual: "手动备份",
  beforeMaintenance: "维护前备份",
  beforeWorldRollback: "地图恢复前",
  beforeConfigRollback: "配置恢复前",
  beforeRollback: "局部恢复前",
};

async function renderBackupTimeline(view, status) {
  const backups = await rpc("backups");
  if (!view.isConnected) return;
  const controls = group(view, "停服备份");
  const stopped = status.state === "stopped" || status.state === "failed";
  const create = button("创建备份", () => mutate("backup"), true);
  create.disabled = !stopped;
  controls.append(
    el(
      "p",
      stopped
        ? "完整保存服务端目录。外部数据库需单独备份。"
        : "保存并停止服务器后可创建备份或局部回滚。",
    ),
  );
  controls.append(create);
  let selectedId=backups[0]?.id;
  renderBookmarks(controls,backups,()=>selectedId);
  const timeline = group(view, "备份时间轴");
  if (!backups.length) {
    timeline.append(el("p", "还没有备份。"));
    return;
  }
  const list = el("ol", null, "backup-timeline");
  const detail = el("div", null, "backup-detail");
  const panes = el("div", null, "backup-panes");
  panes.append(list, detail);
  timeline.append(panes);
  function choose(backup) {
    selectedId = backup.id;
    controls.dispatchEvent(new CustomEvent("backupselected",{detail:backup}));
    for (const button of list.querySelectorAll("button"))
      button.setAttribute("aria-pressed", String(button.dataset.id === selectedId));
    detail.replaceChildren(
      el("h3", new Date(backup.createdAt * 1000).toLocaleString()),
    );
    const restore = button(
      "局部恢复…",
      () => confirmRollback(view, backup),
      true,
    );
    restore.disabled = !stopped;
    const reason = backupTrigger[backup.trigger] || "历史备份";
    detail.append(
      el("p", `${reason} · ${backup.count} 个文件 · 完整快照`),
      restore,
    );
    renderTrials(detail,backup);
    renderInventory(detail,backup);
    addTodoAction(detail,{kind:"backup",id:backup.id});
    const copy = el("details");
    copy.append(el("summary", "仅提取文件到新目录"));
    const dest = field(copy, "副本的新目录", "restoreRoot");

    row(
      copy,
      button("恢复到新目录", () =>
        mutate("restore", {
          backupId: backup.id,
          destination: dest.value.trim(),
        }),
      ),

    );
    detail.append(copy);
  }
  const rows = viewportRows(list, list, 64, (backup) => {
    const item = el("li");
    const selected = buttonElement("");
    const time = el("time", new Date(backup.createdAt * 1000).toLocaleString());
    time.dateTime = new Date(
      backup.createdAtMs ?? backup.createdAt * 1000,
    ).toISOString();
    selected.append(
      time,
      el(
        "small",
        `${backupTrigger[backup.trigger] || "历史备份"} · ${backup.count} 个文件`,
      ),
    );
    selected.onclick = () => choose(backup);
    selected.dataset.id = backup.id;
    selected.setAttribute("aria-pressed", String(selectedId === backup.id));
    item.append(selected);
    return item;
  });
  rows.update(backups);
  choose((openedTarget?.kind==="backup" && backups.find(b=>b.id===openedTarget.id))||backups[0]);
  openedTarget=undefined;
}

function confirmRollback(view, backup) {
  const dialog = el("dialog", null, "rollback-dialog");
  const heading = el("h2", "确认局部恢复");
  heading.id = "rollback-title";
  dialog.setAttribute("aria-labelledby", heading.id);
  const world = el("input");
  const config = el("input");
  const options = el("div", null, "rollback-options");
  for (const [check, label, caption] of [
    [
      world,
      "仅恢复地图",
      "恢复区块、实体和 POI，保留背包和进度。从箱子拿走的物品可能同时出现在旧箱子与当前背包。",
    ],
    [
      config,
      "仅恢复配置与 Mod",
      "覆写预览列出的设置与 Mod。保留备份中没有列出的文件。",
    ],
  ]) {
    check.type = "checkbox";
    const field = el("label");
    const text = el("span");
    text.append(el("strong", label), el("small", caption));
    field.append(check, text);
    options.append(field);
  }
  const report = el("p", "选择需要恢复的内容。");
  report.setAttribute("role", "status");
  const paths = el("ul", null, "rollback-paths");
  const cancel = buttonElement("取消");
  cancel.onclick = () => dialog.close();
  const apply = buttonElement("确认恢复", true);
  apply.disabled = true;
  let plan;
  let revision = 0;
  const id = server;
  const scope = () => ({ world: world.checked, config: config.checked });
  async function preview() {
    const turn = ++revision;
    plan = undefined;
    apply.disabled = true;
    paths.replaceChildren();
    const selected = scope();
    if (!selected.world && !selected.config) {
      report.textContent = "选择需要恢复的内容。";
      return;
    }
    report.textContent = "正在读取备份清单…";
    try {
      const result = await rpc("previewRollback", {
        id,
        backupId: backup.id,
        scope: selected,
      });
      if (turn !== revision || !dialog.open) return;
      plan = result;
      report.textContent = result.count
        ? `将恢复 ${result.count} 处。套件先为当前状态创建安全备份。`
        : "此快照在所选范围内没有可恢复项。";
      for (const path of result.targets) paths.append(el("li", path));
      if (result.count > result.targets.length)
        paths.append(
          el("li", `另有 ${result.count - result.targets.length} 处`),
        );
      apply.disabled = !result.count;
    } catch (error) {
      if (turn === revision && dialog.open) report.textContent = error.message;
    }
  }
  let busy = false;
  apply.onclick = async () => {
    if (active || !plan?.count) return;
    active = busy = true;
    const selected = scope();
    apply.disabled = cancel.disabled = world.disabled = config.disabled = true;
    report.textContent = "正在校验数据并创建安全备份…";
    try {
      const result = await rpc("restoreScoped", {
        id,
        backupId: backup.id,
        scope: selected,
        planToken: plan.token,
        requestId: intent(),
      });
      dialog.close();
      if (!view.isConnected) return;
      await show("backups");
      note("已恢复 " + result.count + " 处。恢复前状态已保存到时间轴。");
    } catch (error) {
      report.textContent = error.message;
      apply.disabled =
        cancel.disabled =
        world.disabled =
        config.disabled =
          false;
    } finally {
      busy = active = false;
    }
  };
  world.onchange = config.onchange = () => void preview();
  dialog.addEventListener("cancel", (event) => {
    if (busy) event.preventDefault();
  });
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
  dialog.append(heading, options, report, paths);
  row(dialog, cancel, apply);
  view.append(dialog);
  dialog.showModal();
}
