const backupTrigger = {
  manual: "手动备份",
  beforeMaintenance: "维护前备份",
  beforeWorldRollback: "地图恢复前",
  beforeConfigRollback: "配置恢复前",
  beforeRollback: "局部恢复前",
};

const backupSelections = new Map();

async function renderBackupTimeline(view, status, lineage) {
  const backups = await rpc("backups");
  if (!view.isConnected) return;
  const controls = group(view, "备份与书签");
  const stopped = status.state === "stopped" || status.state === "failed";
  const create = button("创建备份", () => mutate("backup"), true,
    "停服后保存服务端目录，适合换核心或升级整合包之前。只想经常保存游戏进度，用「世界回退点」。");
  create.disabled = !stopped;
  controls.append(
    el(
      "p",
      stopped
        ? "完整保存服务端目录。外部数据库需单独备份。"
        : "开服时可以先记下世界书签。保存并停服后可创建完整备份。",
    ),
  );
  controls.append(create);
  let selectedId=backups[0]?.id;
  renderBookmarks(controls,backups,()=>selectedId);
  controls.classList.add("backup-tools");
  const timeline = group(view, "备份时间轴");
  timeline.classList.add("backup-browser");
  view.prepend(timeline);
  const tools = el("div",null,"timeline-heading");
  tools.append(timeline.querySelector("h2"),create);
  timeline.prepend(tools);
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
    backupSelections.set(server, backup.id);
    controls.dispatchEvent(new CustomEvent("backupselected",{detail:backup}));
    for (const button of list.querySelectorAll("button"))
      button.setAttribute("aria-pressed", String(button.dataset.id === selectedId));
    detail.replaceChildren(
      el("h3", new Date(backup.createdAt * 1000).toLocaleString()),
    );
    const restore = button(
      "恢复到「" + serverCaption() + "」…",
      () => confirmRollback(view, backup, lineage),
      false, "下一步先预览要替换的地图或配置。确认后改的是原服；只想检查备份，请建独立副本。",
    );
    restore.disabled = !stopped;
    const reason = backupTrigger[backup.trigger] || "历史备份";
    detail.append(
      el("p", `${reason} · ${backup.count} 个文件 · 完整快照`),
    );
    renderInventory(detail,backup);
    const actions = el("section", null, "snapshot-actions");
    actions.append(el("h3","整份备份"));
    detail.append(actions);
    renderTrials(actions,backup);
    addTodoAction(actions,{kind:"backup",id:backup.id});
    const copy = inlineAction(actions, "完整提取到新目录…", "把这份备份的文件另存到新目录，便于检查或搬走。不会替换原服，也不会启动测试服。");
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
    actions.append(restore);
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
  const targeted = openedTarget?.kind === "backup" ? openedTarget.id : "";
  const selected = backups.find(b => b.id === (targeted || backupSelections.get(server)));
  if (targeted && !selected) {
    selectedId = "";
    detail.textContent = "原先选择的备份已不在时间轴中。请重新选择。";
    for (const b of list.querySelectorAll("button")) b.setAttribute("aria-pressed","false");
  } else choose(selected || backups[0]);
  openedTarget=undefined;
}

function confirmRollback(view, backup, lineage) {
  const dialog = el("dialog", null, "rollback-dialog");
  const heading = el("h2", "恢复到「" + serverCaption() + "」？");
  const context = el("p", (lineage ? "目标是测试副本" : "目标是当前服务器") + " · 备份于 " + new Date(backup.createdAt * 1000).toLocaleString(), "restore-context");
  heading.id = "rollback-title";
  dialog.setAttribute("aria-labelledby", heading.id);
  const world = el("input");
  const config = el("input");
  const options = el("div", null, "rollback-options");
  for (const [check, label, caption] of [
    [
      world,
      "地图区块、实体和兴趣点",
      "恢复区块、实体和 POI，保留背包和进度。从箱子拿走的物品可能同时出现在旧箱子与当前背包。",
    ],
    [
      config,
      "服务器配置与模组",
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
  let requestId;
  let revision = 0;
  const id = server;
  const scope = () => ({ world: world.checked, config: config.checked });
  async function preview() {
    const turn = ++revision;
    plan = undefined;
    apply.textContent = "确认恢复";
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
      if (selected.config && result.preservesPlayerLedgers !== true) {
        report.textContent =
          "当前服主套件不能确认会保留玩家余额账本。请更新后再恢复配置与 Mod，或只选地图。";
        return;
      }
      const n = result.byScope;
      if (!result.token || !Array.isArray(result.targets) ||
          !Number.isSafeInteger(result.count) || result.count < result.targets.length ||
          (result.count > 0 && !result.targets.length) ||
          (n !== undefined && (!n || ![n.world, n.config].every(v => Number.isSafeInteger(v) && v >= 0)
           || n.world + n.config !== result.count || (!selected.world && n.world) || (!selected.config && n.config)))) {
        throw Error("恢复计划与范围不一致，未执行。请刷新备份。");
      }
      const info = [];
      if (n) {
        if (selected.world) info.push(n.world ? "地图 " + n.world + " 处" : "地图 0 处，本次不会恢复地图。");
        if (selected.config) info.push(n.config ? "配置与模组 " + n.config + " 处" : "配置与模组 0 处，本次不改动配置与模组。");
      } else {
        info.push("共 " + result.count + " 处。旧套件无法分别核实数量，请查看清单或单独勾选。");
      }
      if (result.count) {
        info.push("替换既有内容前会留下安全备份。");
        apply.textContent = (n?.world === 0 ? "仅恢复配置与模组 " : n?.config === 0 ? "仅恢复地图 " : "按清单恢复 ") + result.count + " 处";
      }
      if (selected.config) info.push("不替换玩家余额账本。");
      report.textContent = info.join("  ");
      plan = result;
      requestId = intent();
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
    if (active || !plan?.count || !view.isConnected || server !== id) return;
    active = busy = true;
    const selected = scope();
    apply.disabled = cancel.disabled = world.disabled = config.disabled = true;
    report.textContent = "正在校验并恢复…";
    try {
      const result = await rpc("restoreScoped", {
        id,
        backupId: backup.id,
        scope: selected,
        planToken: plan.token,
        requestId,
      });
      if (result?.backupId !== backup.id || result.count !== plan.count ||
          result.byScope?.world !== plan.byScope?.world || result.byScope?.config !== plan.byScope?.config ||
          !(result.safetyBackupId === null || typeof result.safetyBackupId === "string")) {
        plan = undefined;
        throw Error("回执与预览不一致。请核对时间轴与服务器文件，暂勿重复操作。");
      }
      dialog.close();
      if (!view.isConnected) return;
      await show("backups");
      const detail =
        typeof result.safetyBackupId === "string"
          ? "恢复前的相关内容已在时间轴留底。"
          : "本次未替换既有内容，未创建安全备份。";
      const scope = result.byScope?.world === 0 ? "地图未改动。" : result.byScope?.config === 0 ? "配置与模组未改动。" : "";
      note(`已恢复 ${result.count} 处。${scope}${detail}`);
    } catch (error) {
      report.textContent = error.message;
      apply.disabled = !plan?.count;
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
  dialog.append(heading, context, options, report, paths);
  row(dialog, cancel, apply);
  view.append(dialog);
  dialog.showModal();
}
