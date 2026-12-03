async function renderDashboard(
  view,
  current,
  status,
  lineage,
  summary,
  identity,
  state,
) {
  const [facts, prefs] = await Promise.all([
    rpc("details"),
    rpc("preferences"),
  ]);
  if (!view.isConnected) return;
  const deck = el("section", null, "command-deck");
  view.prepend(deck);
  const originName = lineage && servers.find((item) => item.id === lineage.source)?.name;
  $("h1").textContent = originName ? originName + " · 测试副本" : current.name + (lineage ? "（测试副本）" : "");
  identity.querySelector("strong").remove();
  $("#page-target").replaceChildren(summary);
  const core = [
    facts.kind === "Unknown" ? "核心待确认" : facts.kind,
    facts.version,
  ]
    .filter(Boolean)
    .join(" ");
  identity.append(el("small", "本机 · " + core + " · 端口 " + facts.port));
  if (originName) identity.append(el("small", "登记名称：" + current.name));
  state.setAttribute("role", "status");

  const control = el("div", null, "cockpit-controls");
  const actions = el("div", null, "cockpit-actions");
  const power = buttonElement("", true);
  const powerLabel = el("span");
  const powerIcon = el("span", null, "power-icon");
  power.append(powerIcon, powerLabel);
  const refresh = catalogButton("刷新状态", () => show("overview"));
  actions.append(power, refresh);
  control.append(actions);
  const warning = el("p", "", "tps-warning cockpit-warning");
  warning.setAttribute("role", "alert");
  deck.append(warning);
  const telemetry = el("dl", null, "cockpit-telemetry");
  const gauges = [
    ["在线玩家数", "onlinePlayers", ""],
    ["实时 TPS", "tps", ""],
    ["内存占用率", "heapPercent", "%"],
  ].map(([label, key, unit]) => {
    const tile = el("div");
    const value = el("dd");
    const availability = el("small");
    tile.append(el("dt", label), value, availability);
    telemetry.append(tile);
    return { value, availability, key, unit };
  });
  const readings = el("div");
  readings.append(telemetry);
  const offlineReadings = el("div");
  const missingCore = !launchJar(facts, prefs);
  const missingJava = !prefs.java && !facts.version;
  offlineReadings.append(
    el("strong", missingCore ? "还没选开服程序" : missingJava ? "还没选 Java" : "等待开服"),
    el("small", missingCore ? "指定这台服使用的核心 JAR 后才能启动。" :
      missingJava ? "未识别出游戏版本，需先指定 Java 运行环境。" : "开服后显示在线玩家数、TPS 和内存占用。"),
  );
  offlineReadings.className = "cockpit-readiness";
  control.prepend(readings, offlineReadings);
  deck.append(control);
  const review = lineage && el("input");
  if (review) {
    review.type = "checkbox";
    const label = el("label", null, "toggle cockpit-review");
    label.append(
      review,
      document.createTextNode("已核对插件数据库、外部连接和路径与正式服隔离"),
    );
    deck.append(label);
  }

  const offline = () => status.state === "stopped" || status.state === "failed";
  let worldDetail;
  function repaint(pending) {
    const shown = pending || status.state;
    const noProcess = shown === "stopped" || shown === "failed";
    readings.hidden = noProcess;
    offlineReadings.hidden = !noProcess;
    updateTpsWarning(warning, shown === "running" ? status.telemetry : null);
    if (state.dataset.state !== shown) {
      state.dataset.state = shown;
      state.textContent = cockpitState(shown);
      if (shown === "running" && worldDetail) {
        rpc("details")
          .then((details) => {
            if (worldDetail.isConnected)
              worldDetail.textContent = details.worlds.join("、") || "尚未生成";
          })
          .catch(() => {});
      }
    }
    const label =
      pending === "starting"
        ? "正在启动…"
        : shown === "stopping"
          ? "正在停服…"
          : offline()
            ? (missingCore ? "选择开服程序" : missingJava ? "选择 Java" : "启动服务器")
            : "保存并停服";
    if (powerLabel.textContent !== label) {
      powerLabel.textContent = label;
      powerIcon.replaceChildren(
        $(
          "#icon-" + (offline() && !pending ? (missingCore || missingJava ? "FolderOpen" : "Play") : "Square"),
        ).content.cloneNode(true),
      );
    }
    power.classList.toggle("danger", !offline() || pending === "stopping");
    power.disabled = !!pending || status.state === "stopping";
    refresh.disabled = !!pending;
    for (const { value, availability, key, unit } of gauges) {
      const number = status.telemetry?.[key];
      const available = !offline() && Number.isFinite(number) && number >= 0;
      const display = available
        ? number.toLocaleString("zh-CN", { maximumFractionDigits: 1 }) + unit
        : "—";
      const hint = available ? "" : offline() ? "服务器离线" : "暂未采集";
      if (value.textContent !== display) value.textContent = display;
      const visibleHint = available || noProcess ? "" : "暂未采集";
      if (availability.textContent !== visibleHint) availability.textContent = visibleHint;
      if (value.title !== hint) value.title = hint;
      if (hint) value.setAttribute("aria-label", hint);
      else value.removeAttribute("aria-label");
    }
  }
  let revision = 0;
  async function refreshStatus() {
    if (!view.isConnected || offline()) return;
    const turn = revision;
    if (!document.hidden) {
      try {
        const update = await rpc("status");
        if (turn !== revision || !view.isConnected) return;
        status = update;
        repaint();
      } catch (e) {
        if (turn === revision && view.isConnected) note(e.message);
        return;
      }
    }
    scheduleStatus();
  }
  function scheduleStatus() {
    if (view.isConnected && !offline())
      dashboardTimer = setTimeout(refreshStatus, 2500);
  }
  power.onclick = async () => {
    if (active) return;
    const starting = offline();
    if (starting && missingCore) {
      openedTarget = {server, kind: "startup", id: "core"};
      await show("startup");
      note("请选择实际开服的核心 JAR。目录中的代理、插件和启动脚本可在资料中查看。");
      return;
    }
    if (starting && missingJava) {
      openedTarget = {server, kind: "startup", id: "java"};
      await show("startup");
      note("请选择 Java 可执行文件并保存启动参数。");
      return;
    }
    ++revision;
    clearTimeout(dashboardTimer);
    active = true;
    note("");
    repaint(starting ? "starting" : "stopping");
    try {
      const input = starting
        ? {
            java:
              prefs.java ||
              (await rpc("prepareJava", { version: facts.version })),
            jar: launchJar(facts, prefs),
            reviewedExternal: !!review?.checked,
          }
        : {};
      if (!view.isConnected) return;
      status = await rpc(starting ? "start" : "stop", {
        ...input,
        requestId: intent(),
      });
    } catch (e) {
      if (view.isConnected) {
        note(e.message);
        status = await rpc("status").catch(() => status);
      }
    } finally {
      active = false;
      if (view.isConnected) {
        repaint();
        scheduleStatus();
      }
    }
  };
  state.textContent = cockpitState(status.state);
  repaint();
  scheduleStatus();

  const context = el("div", null, "cockpit-context");
  view.append(context);
  const information = group(context, "世界与维护");
  const cards = {
    showWorlds: ["世界", facts.worlds.join("、") || "尚未生成"],
    showBackups: ["最近备份", "读取中…"],
    showMaintenance: ["下次维护", "读取中…"],
  };
  for (const key of prefs.order) {
    if (!prefs[key]) continue;
    const item = entry(information, ...cards[key]);
    const detail = item.querySelector("small");
    if (key === "showWorlds") { worldDetail = detail; continue; }
    const source = key === "showBackups" ? rpc("latestBackup") : rpc("pendingSummary");
    source.then((result) => {
      if (!detail.isConnected) return;
      detail.textContent = key === "showBackups"
        ? (result ? new Date(result.createdAt * 1000).toLocaleString() : "尚未备份")
        : result.count + " 项改动";
      if (key === "showBackups" && result?.id) item.append(taskButton("查看这份备份", () => {
        openedTarget = {server,kind:"backup",id:result.id};
        return openFromOverview("backups");
      }));
      if (key === "showMaintenance" && result.count) item.append(taskButton("查看维护草稿", () => openFromOverview("maintenance")));
    }).catch((e) => { if (detail.isConnected) detail.textContent = e.message; });
  }
  entry(information, "目录", current.root.replace(/^\\\\\?\\/, ""));
  const events = group(context, "最近的服务端输出");
  const firstOutput = renderRecentOutput(events, current.id);
  if(lineage){const evidence=group(context,"这份副本从哪里来"); entry(evidence,"来源备份",lineage.backupId);
    const run=await rpc("runEvidence",{id:current.id});
    if(run?.readyAt && view.isConnected){entry(evidence,"最近一次就绪",when(run.readyAt));if(run.checkedInGame)entry(evidence,"服主核对",run.checkedInGame.note);
    else {const memo=inputText(evidence,"在游戏里实际核对了什么");evidence.append(taskButton("记录人工核对",async()=>{await rpc("confirmWorldCheck",{id:current.id,generation:run.generation,note:memo.value});if(view.isConnected)await show("overview");}));}}}
  if (prefs.clients.length) {
    const panel = group(context, "用客户端测试");
    for (const client of await rpc("clients"))
      if (prefs.clients.includes(client.id))
        panel.append(
          button(client.name + " · 连接本机 " + facts.port, async () => {
            await rpc("join", { client: client.id });
            note("已启动客户端");
          }),
        );
  }
  await firstOutput;
}

function cockpitState(state) {
  return state === "stopped"
    ? "离线"
    : state === "running"
      ? "运行中"
      : states[state] || state;
}

function launchJar(facts, prefs) {
  return prefs.jar || facts.launchJar || "";
}
