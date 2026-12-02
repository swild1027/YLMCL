// Local world checkpoints and panel-owned backups are deliberately separate stores.
function backupSize(n) {
  if (typeof n !== "number" || !Number.isFinite(n) || n < 0) return "未知";
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let unit = 0;
  while (n >= 1024 && unit < units.length - 1) {
    n /= 1024;
    unit++;
  }
  return (
    (unit ? n.toLocaleString("zh-CN", { maximumFractionDigits: 2 }) : n) +
    " " +
    units[unit]
  );
}
function confirmPointAction(view, title, description, action) {
  const dialog = el("dialog", null, "rollback-dialog"),
    heading = el("h2", title);
  dialog.setAttribute("aria-label", title);
  const cancel = buttonElement("取消"),
    ok = taskButton("确认" + action.label, async () => {
      cancel.disabled = true;
      const editable = [
        ...dialog.querySelectorAll("input,.point-range-link"),
      ].filter((node) => !node.disabled);
      editable.forEach((node) => (node.disabled = true));
      try {
        await action.run();
        if (dialog.open) dialog.close();
      } catch (e) {
        message.textContent = e.message;
      } finally {
        cancel.disabled = false;
        editable.forEach((node) => (node.disabled = false));
      }
    });
  cancel.onclick = () => dialog.close();
  dialog.addEventListener("cancel", (e) => {
    if (cancel.disabled) e.preventDefault();
  });
  const message = el("p", description);
  message.setAttribute("role", "status");
  dialog.append(heading, message);
  action.controls?.(dialog, ok, message);
  row(dialog, cancel, ok);
  view.append(dialog);
  dialog.addEventListener("close", () => dialog.remove(), { once: true });
  dialog.showModal();
  cancel.focus();
}

function pointAssets(scope) {
  if (!scope) return ["这个旧点未记录资产范围，不能据此确认宝可梦或余额。"];
  const lines = [];
  const database = {
    mongodb: "MongoDB",
    mysql: "MySQL",
    postgresql: "PostgreSQL",
    sqlite: "SQLite",
  };
  if (scope.cobblemon === "nbt" || scope.cobblemon === "json")
    lines.push(
      "宝可梦队伍和盒子 · 随世界恢复（" + scope.cobblemon.toUpperCase() + "）",
    );
  else if (scope.cobblemon !== "none")
    lines.push(
      scope.cobblemon === "mongodb"
        ? "宝可梦队伍和盒子 · MongoDB 不随世界回退"
        : "宝可梦队伍和盒子 · 未核实存储，不能保证同步恢复",
    );
  if (scope.beconomy === "localJson")
    lines.push("玩家余额 · 本地 JSON 账本随世界恢复");
  else if (scope.beconomy !== "none")
    lines.push(
      database[scope.beconomy]
        ? "玩家余额 · " + database[scope.beconomy] + " 账本不随世界回退"
        : "玩家余额 · 未核实存储，不能保证同步恢复",
    );
  return lines;
}
function assetChange(saved, current) {
  if (!current) return "当前存储设置未读到";
  const lines = [];
  if ((saved?.cobblemon ?? "none") !== current.cobblemon)
    lines.push("宝可梦存储设置已与取点时不同");
  if ((saved?.beconomy ?? "none") !== current.beconomy)
    lines.push("余额存储设置已与取点时不同");
  return lines.join("；");
}

function presentStorage(scope) {
  if (!scope) return "未核对";
  const labels = {
    none: "未检测到设置",
    unknown: "未核实",
    nbt: "本地 NBT",
    json: "本地 JSON",
    localJson: "本地 JSON",
    sqlite: "SQLite",
    mysql: "MySQL",
    mongodb: "MongoDB",
    postgresql: "PostgreSQL",
  };
  return (
    "宝可梦 " +
    (labels[scope.cobblemon] || "未核实") +
    " / 余额 " +
    (labels[scope.beconomy] || "未核实")
  );
}

function restorePartControls(available, parts, notice) {
  return (dialog, ok, message) => {
    const full = message.textContent;
    const link = buttonElement("调整恢复范围…", false, "默认把这个点能恢复的内容一起回退。只有打算保留部分现状时才需要改；没选的内容不会回退。");
    link.classList.add("point-range-link");
    link.setAttribute("aria-expanded", "false");
    const fields = el("fieldset", null, "point-range-fields");
    fields.append(el("legend", "选择要恢复的内容"));
    fields.hidden = true;
    const update = () => {
      const selected = Object.keys(parts).filter((k) => parts[k]);
      ok.disabled = !selected.length;
      const partial = Object.keys(available).some(
        (k) => available[k] && !parts[k],
      );
      ok.textContent = partial ? "确认局部恢复" : "确认回退世界";
      const names = { world: "世界与背包", pokemon: "宝可梦", balance: "余额" };
      message.textContent = !selected.length
        ? "至少选择一项要恢复的内容。"
        : partial
          ? "本次仅恢复：" +
            selected.map((k) => names[k]).join("、") +
            "。未选项保持现状，背包与交易记录可能不再对应。" +
            notice
          : full;
    };
    for (const [key, label] of [
      ["world", "世界与玩家背包"],
      ["pokemon", "宝可梦存储（队伍和盒子）"],
      ["balance", "玩家余额"],
    ]) {
      if (!available[key]) continue;
      const row = el("label"),
        input = el("input");
      input.type = "checkbox";
      input.checked = parts[key];
      input.dataset.part = key;
      input.onchange = () => {
        parts[key] = input.checked;
        update();
      };
      row.append(input, document.createTextNode(label));
      fields.append(row);
    }
    link.onclick = () => {
      fields.hidden = !fields.hidden;
      link.setAttribute("aria-expanded", String(!fields.hidden));
      link.textContent = fields.hidden ? "调整恢复范围…" : "收起恢复范围";
    };
    if (available.pokemon)
      fields.append(
        el("small", "宝可梦选项只管队伍和盒子；图鉴等其他世界进度随世界处理。"),
      );
    dialog.append(link, fields);
    update();
  };
}
function pointModeHint(mode, stopped) {
  if (mode.pending) return "有一次取点尚未收尾。继续保存不会重新取点。";
  if (!mode.supported)
    return "当前启动入口已改变，不会向其他版本加载取点组件。";
  if (mode.active) return "无需停服；固定存档时游戏可能短暂停顿。";
  if (mode.problem)
    return "本次运行未确认安全保存能力，仍可停服取点：" + mode.problem;
  if (mode.slowProbe)
    return "服务器已启动，但还未确认安全取点边界。仍保留停服路线；收到有效回执后会自动更新。";
  if (mode.probing)
    return "正在与游戏线程核对保存接口和世界范围。收到回执前不会在线读取存档。";
  if (!mode.enabled)
    return stopped
      ? mode.platform + " · 可在下次开服时验证在线保存能力。"
      : "正常停服后可启用，不会替你重启。";
  if (!mode.installed)
    return "组件缺失或与内置版本不同。停服后可补装；不会覆盖已有的不同文件。";
  if (mode.state === "starting") return "正在等待服务器就绪，无需重复启动。";
  return stopped
    ? "下次从工作台启动 " + mode.platform + " 时自动验证，无需安装玩家端组件。"
    : "本次运行未启用组件，请停服核对启动入口。";
}
async function renderWorldPoints(view, status, stateBadge) {
  const id = server;
  let stopped = ["stopped", "failed"].includes(status.state);
  const intro = group(view, "给当前世界留一个回退点");
  intro.classList.add("worldpoint-create");
  intro.append(
    el(
      "p",
      "保存世界、维度和玩家数据，相同的数据块只存一次。额外收录的本地资产会在点内标明；不包含服务端程序或外部数据库。",
    ),
  );
  const modeBar = el("div", null, "worldpoint-mode");
  intro.append(modeBar);
  const name = inputText(intro, "回退点名称（可选）");
  name.placeholder = "例如：开荒第一周";
  name.maxLength = 80;
  const progress = el("p");
  progress.setAttribute("role", "status");
  let mode,
    busy = false;
  const create = buttonElement("创建世界回退点", true);
  create.disabled = true;
  create.onclick = async () => {
    if (busy || create.disabled) return;
    busy = true;
    create.disabled = true;
    intro.setAttribute("aria-busy", "true");
    const online = mode.active || Boolean(mode.pending);
    progress.textContent = online
      ? "正在固定世界并保存新增数据块，可以离开此页。"
      : "正在读取世界并保存新增数据块…";
    try {
      const result = await rpc(
        online ? "createOnlinePoint" : "createWorldPoint",
        {
          id,
          name: mode.pending?.name ?? name.value,
          requestId: mode.pending?.requestId ?? intent(),
        },
      );
      if (!view.isConnected) return;
      selected = result.id;
      name.value = "";
      await load();
      progress.textContent =
        "回退点已保存 · 新增块数据 " +
        backupSize(result.addedPackedBytes) +
        (result.stagingRetained ? "。临时副本未清理，可继续处理。" : "");
    } catch (e) {
      if (view.isConnected) progress.textContent = e.message;
    } finally {
      busy = false;
      intro.removeAttribute("aria-busy");
      if (view.isConnected)
        await refreshMode().catch((e) => {
          progress.textContent += " · " + e.message;
        });
    }
  };
  intro.append(create, progress);
  async function refreshMode() {
    const lastPending = mode?.pending?.requestId;
    mode = await rpc("onlinePointMode", { id });
    if (!view.isConnected) return;
    stateBadge.textContent = states[mode.state] || mode.state;
    stateBadge.dataset.state = mode.state;
    stopped = ["stopped", "failed"].includes(mode.state);
    const rollback = view.querySelector("[data-world-rollback]");
    if (rollback) rollback.disabled = !stopped;
    if (
      mode.probing ||
      ["starting", "stopping"].includes(mode.state) ||
      (mode.pending && !busy)
    ) {
      clearTimeout(dashboardTimer);
      dashboardTimer = setTimeout(
        () => {
          if (view.isConnected) refreshMode().catch((e) => note(e.message));
        },
        mode.slowProbe ? 7000 : 2000,
      );
    }
    modeBar.replaceChildren();
    create.textContent = mode.pending
      ? "继续保存这次回退点"
      : mode.active
        ? "创建在线回退点"
        : "创建世界回退点";
    create.disabled = busy || !(stopped || mode.active || mode.pending);
    explainAction(create, mode.pending
      ? "接着保存上次已经固定的那一刻，不会用现在的世界覆盖它。"
      : mode.active ? "玩家不用退出。保存世界和背包时游戏可能短暂停顿；这不是整服备份。"
      : "给这时的地图和背包留一份，以后可以一起回退。停服后可建点，这个按钮不会替你停服。");
    name.disabled = Boolean(mode.pending);
    if (mode.pending) name.value = mode.pending.name;
    if (lastPending && !mode.pending) await load();
    if (!view.isConnected) return;
    if (!mode.supported && !mode.enabled && !mode.pending) {
      modeBar.hidden = stopped;
      if (!stopped)
        modeBar.append(el("p", "此启动入口只支持停服取点。不会自动停服。"));
      return;
    }
    modeBar.hidden = false;
    const info = el("div");
    info.append(
      el(
        "strong",
        mode.active
          ? "在线取点已启用"
          : mode.enabled
            ? "已配置在线取点"
            : "可启用在线取点",
      ),
    );
    info.append(el("p", pointModeHint(mode, stopped)));
    modeBar.append(info);
    if (stopped && mode.pending) {
      const task = mode.pending.requestId;
      modeBar.append(
        taskButton("放弃未完成任务…", () =>
          confirmPointAction(
            view,
            "放弃未完成的取点？",
            "只清理这次任务的临时文件，不会删除已保存的回退点或改写世界。",
            {
              label: "放弃",
              run: async () => {
                await rpc("discardOnlinePoint", {
                  id,
                  task,
                  requestId: intent(),
                });
                await refreshMode();
                name.value = "";
                progress.textContent = "已清理这次任务，可以重新创建回退点。";
              },
            },
          ),
        ),
      );
    }
    if (stopped && mode.enabled && !mode.installed && mode.supported) {
      modeBar.append(
        taskButton("补装内置组件", async () => {
          await rpc("setOnlinePoints", {
            id,
            enabled: true,
            requestId: intent(),
          });
          await refreshMode();
        }),
      );
    }
    if (stopped && !mode.pending) {
      const enable = !mode.enabled;
      modeBar.append(
        taskButton(enable ? "启用在线取点…" : "关闭在线取点…", () =>
          confirmPointAction(
            view,
            enable ? "启用在线取点？" : "关闭在线取点？",
            enable
              ? "下次从工作台开服时加载通用协作组件。只有游戏确认能完整保存世界才开放在线取点。不会改写 mods、plugins 或原备份计划；每个在途点临时需要一份存档空间。"
              : "下次启动不再连接取点组件。已保存的点和原有模组文件都会保留。",
            {
              label: enable ? "启用" : "关闭",
              run: async () => {
                await rpc("setOnlinePoints", {
                  id,
                  enabled: enable,
                  requestId: intent(),
                });
                await refreshMode();
              },
            },
          ),
        ),
      );
    }
  }
  const panel = group(view, "已保存的回退点"),
    summary = el("p"),
    body = el("div");
  panel.append(summary, body);
  let selected = "";
  async function load() {
    const [list, current] = await Promise.all([
      rpc("worldPoints", { id }),
      rpc("worldPointAssetSettings", { id }).catch(() => null),
    ]);
    if (!view.isConnected) return;
    summary.textContent =
      list.points.length +
      " 个回退点 · 仓库文件合计 " +
      backupSize(list.repositoryBytes);
    body.replaceChildren();
    if (!list.points.length) {
      body.append(
        el("p", "还没有世界回退点。整服备份仍在旁边的「整服备份」中。"),
      );
      return;
    }
    const panes = el("div", null, "backup-panes"),
      choices = el("div", null, "point-choices"),
      detail = el("section", null, "backup-detail");
    body.append(panes);
    panes.append(choices, detail);
    function select(p) {
      selected = p.id;
      for (const b of choices.children)
        b.setAttribute("aria-pressed", String(b.dataset.id === selected));
      detail.replaceChildren(
        el("h3", p.name || when(p.createdAt)),
        el(
          "p",
          Object.keys(p.worlds).join("、") + " · " + p.fileCount + " 个文件",
        ),
      );
      const facts = el("dl", null, "point-sizes");
      for (const [label, value] of [
        ["存档原始大小", p.logicalBytes],
        ["本次新增入库块（含元数据）", p.addedPackedBytes],
      ]) {
        const pair = el("div");
        pair.append(el("dt", label), el("dd", backupSize(value)));
        facts.append(pair);
      }
      detail.append(
        facts,
        el(
          "p",
          "恢复副本不会更改原服。要替换正在使用的存档，须先停服，再确认回退。",
        ),
      );
      const relevant = [p.assetScope, current].some(
        (s) => s && (s.cobblemon !== "none" || s.beconomy !== "none"),
      );
      if (relevant) {
        const meta = el("small", null, "worldpoint-asset-note");
        const change = assetChange(p.assetScope, current);
        meta.textContent = [
          p.assetScopeSource === "stoppedConfig" ? "按停服配置核对" : "",
          ...pointAssets(p.assetScope),
          change && change + "。当前：" + presentStorage(current),
        ]
          .filter(Boolean)
          .join(" · ");
        detail.append(meta);
      }
      const rollback = taskButton("回到这个时间点…", async () => {
        const { current: live, available } = await rpc(
          "worldPointRestoreOptions",
          { id, point: p.id },
        );
        if (!detail.isConnected || selected !== p.id) return;
        const parts = { ...available };
        const changed = assetChange(p.assetScope, live);
        const risks = [];
        if (changed) risks.push(changed + "。");
        if (
          !available.pokemon &&
          [p.assetScope?.cobblemon, live.cobblemon].some(
            (x) => x && x !== "none",
          )
        )
          risks.push("宝可梦存储未能配对，不能单独恢复。");
        if (
          !available.balance &&
          [p.assetScope?.beconomy, live.beconomy].some((x) => x && x !== "none")
        )
          risks.push("当前账本不会被替换，余额可能与回退后的背包不一致。");
        const included = [
          "地图与玩家背包",
          ...(available.pokemon ? ["宝可梦队伍和盒子"] : []),
          ...(available.balance ? ["本地余额"] : []),
        ];
        const notice =
          "操作前自动保存当前状态。" +
          risks.join("") +
          (changed ? " 当前：" + presentStorage(live) + "。" : "");
        confirmPointAction(
          view,
          "回退「" + serverCaption() + "」？",
          "默认恢复：" + included.join("、") + "。" + notice,
          {
            label: "回退世界",
            controls:
              available.pokemon || available.balance
                ? restorePartControls(available, parts, notice)
                : undefined,
            run: async () => {
              const result = await rpc("applyWorldPoint", {
                id,
                point: p.id,
                name: p.name,
                requestId: intent(),
                reviewedAssetSettings: live,
                restoreParts: { ...parts },
              });
              if (view.isConnected) {
                await load();
                const selected = Object.entries(result.restoredParts)
                  .filter(([, on]) => on)
                  .map(
                    ([k]) =>
                      ({ world: "世界", pokemon: "宝可梦", balance: "余额" })[
                        k
                      ],
                  );
                note(
                  "已恢复" + selected.join("、") + "。操作前的状态已自动留底。",
                );
              }
            },
          },
        );
      });
      rollback.disabled = !stopped;
      rollback.dataset.worldRollback = "";
      explainAction(rollback, "要让玩家下次进服时回到那一刻，用这个。确认后才替换原服存档，替换前会自动保留当前状态。");
      row(
        detail,
        button(
          "恢复世界副本…",
          async () => {
            const folder = await rpc("pick", { kind: "folder" });
            if (!folder || !detail.isConnected) return;
            const out = await rpc("restoreWorldPoint", {
              id,
              point: p.id,
              destination:
                folder.replace(/[\\/]+$/, "") +
                "/世界副本-" +
                p.id.slice(0, 12),
              requestId: intent(),
            });
            if (view.isConnected) note("世界副本已恢复到 " + out.destination);
          },
          true,
          "只想检查过去的世界，就另存一份。所选时间点会恢复到新目录，原服和玩家现在的进度不变。",
        ),
        rollback,
        taskButton("移除这个回退点…", () =>
          confirmPointAction(
            view,
            "移除「" + (p.name || when(p.createdAt)) + "」？",
            "它将从时间轴消失。其他回退点不受影响；整理仓库后才会释放不再使用的块。",
            {
              label: "移除",
              run: async () => {
                await rpc("forgetWorldPoint", {
                  id,
                  point: p.id,
                  requestId: intent(),
                });
                if (view.isConnected) await load();
              },
            },
          ),
        ),
      );
    }
    for (const p of list.points) {
      const b = buttonElement("");
      b.dataset.id = p.id;
      b.append(
        el("strong", p.name || "世界回退点"),
        el("small", when(p.createdAt)),
      );
      b.onclick = () => select(p);
      choices.append(b);
    }
    select(list.points.find((p) => p.id === selected) || list.points[0]);
  }
  const maintain = inlineAction(panel, "仓库空间", "删掉旧回退点后，想收回磁盘空间再来这里。整理只清理不再被任何回退点使用的数据。");
  maintain.append(
    el(
      "p",
      "总量按仓库文件长度计算，不含文件系统分配开销。整理只回收没有回退点引用的数据，不会按年龄删除回退点。",
    ),
  );
  maintain.append(
    button("整理未引用数据", async () => {
      const v = await rpc("compactWorldPoints", { id, requestId: intent() });
      if (!view.isConnected) return;
      await load();
      note("整理完成，本次释放 " + backupSize(v.releasedBytes));
    }),
  );
  await Promise.all([load(), refreshMode()]);
}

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
        [state, displayed, backupSize(item.bytes)].filter(Boolean).join(" · "),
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
