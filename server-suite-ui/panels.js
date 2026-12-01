// Secrets live only in this transient form and the native credential store, never in view history.
function renderPanelConnection(view, choices) {
  const box = el("section", null, "panel-connect");
  box.hidden = true;
  box.id = "panel-connection";
  const option = libraryCard(
    "连接远程面板",
    "接入 MCSManager 或翼龙已有实例",
    "Server",
    () => {
      if (toggleLibraryForm(choices,option,box)) base.focus();
    },
  );
  option.setAttribute("aria-expanded", "false");
  option.setAttribute("aria-controls", box.id);
  choices.append(option);
  const provider = selectField(box, "游戏管理面板", [
    ["mcsm", "MCSManager"],
    ["pterodactyl", "翼龙 · Client API 1.x"],
  ]);
  const base = inputText(box, "面板地址");
  base.placeholder = "https://panel.example.com";
  const key = inputText(box, "面板 API 密钥");
  key.type = "password";
  key.autocomplete = "off";
  const message = el("p", "这是管理面板的网址，不是玩家进服地址。");
  message.setAttribute("role", "status");
  const selector = el("div");
  const manual = inlineAction(box, "按节点与实例 ID 连接");
  const daemon = inputText(manual, "节点 ID（daemonId）");
  const uuid = inputText(manual, "游戏实例 ID（uuid）");
  const control = el("input");
  control.type = "checkbox";
  const label = el("label", null, "toggle");
  label.append(
    control,
    document.createTextNode(
      "允许对这台游戏服发送启停请求（仍受面板账号权限限制）",
    ),
  );
  const backupGrant = panelBackupGrant();
  const connect = taskButton("验证并接入", async () => {
    const target = selection();
    if (!target?.instance || (provider.value === "mcsm" && !target.daemon)) {
      message.textContent = "先选择一台实例，或填写节点和实例 ID。";
      return;
    }
    const result = await rpc("panelConnect", {
      provider: provider.value,
      base: base.value.trim(),
      key: key.value,
      ...target,
      power: control.checked,
      backupWrite:backupGrant.input.checked,
    });
    if (!box.isConnected) return;
    key.value = "";
    for (const action of ["start", "stop", "restart"])
      deniedPower.delete(result.id + "|" + action);
    await listServers(result.id);
    await show("overview");
  });
  let options = [],
    select,
    revision = 0;
  function selection() {
    if (!manual.hidden)
      return { daemon: daemon.value.trim(), instance: uuid.value.trim() };
    return select && options[select.selectedIndex - 1];
  }
  function clear() {
    revision++;
    options = [];
    select = null;
    selector.replaceChildren();
    daemon.value = uuid.value = "";
    nextPage = null;
    more.hidden = true;
  }
  base.addEventListener("input", clear);
  key.addEventListener("input", clear);
  let nextPage;
  const more = taskButton("读取下一页实例", () => discoverPage(nextPage));
  more.hidden = true;
  const discover = taskButton("读取可管理实例", () => discoverPage(1));
  async function discoverPage(page) {
    if (!page) return;
    if (page === 1) {
      options = [];
      select = null;
      selector.replaceChildren();
    }
    more.hidden = true;
    const turn = ++revision;
    message.textContent = "正在读取面板授权的实例…";
    try {
      const found = await rpc("panelDiscover", {
        provider: provider.value,
        base: base.value.trim(),
        key: key.value,
        page,
      });
      if (!box.isConnected || turn !== revision) return;
      if (!select)
        select = selectField(selector, "绑定哪一台游戏服", [
          ["", "请选择实例"],
        ]);
      for (const s of found.instances) {
        if (
          options.some(
            (x) => x.instance === s.instance && x.daemon === s.daemon,
          )
        )
          continue;
        options.push(s);
        select.add(
          new Option(
            s.name + " · " + s.instance.slice(0, 8),
            String(options.length - 1),
          ),
        );
      }
      nextPage = found.next;
      more.hidden = !nextPage;
      message.textContent = options.length
        ? "只接入选中的游戏服，不会启动或重启它。"
        : "没有列出实例，请检查账号授权。";
    } catch (e) {
      if (box.isConnected && turn === revision) {
        message.textContent = e.message;
        more.hidden = page === 1;
      }
    }
  }
  provider.onchange = () => {
    clear();
    key.value = "";
    more.hidden = true;
    manual.hidden = true;
    manual.previousElementSibling.setAttribute("aria-expanded", "false");
    manual.previousElementSibling.hidden = provider.value !== "mcsm";
    message.textContent =
      provider.value === "mcsm"
        ? "使用面板账号的 API 密钥。"
        : "使用翼龙账号的 Client API 密钥，不需要 Application 管理密钥。";
  };
  box.insertBefore(discover, manual.previousElementSibling);
  box.insertBefore(selector, manual.previousElementSibling);
  selector.after(more);
  box.append(label, backupGrant.label, message, connect);
  view.append(box);
}

const panelObservations = new Map();
const deniedPower = new Set();
async function renderPanelWorkspace(view, current, section) {
  const id = current.id,
    turn = epoch;
  if (section === "overview") {
    $("h1").textContent = current.name;
    $("#page-target").textContent = current.kind;
  } else $("#page-target").textContent = current.name;
  if (section === "panelBackups") {await renderPanelBackups(view,current);return;}
  if (section === "config") {
    await renderPanelConfig(view, current);
    return;
  }
  const header = group(view, section === "logs" ? "管理连接" : "实例状态");
  header.className = "panel-observation";
  header.append(el("small", current.kind + " · " + current.root));
  const state = el("div", null, "panel-status");
  const stamp = el("p");
  const feedback = el("p");
  feedback.setAttribute("role", "status");
  const commands = row(header);
  header.insertBefore(state, commands);
  header.insertBefore(stamp, commands);
  let writing = false,
    reading = false,
    pending = null;
  function paint(value) {
    state.replaceChildren(
      el(
        "strong",
        value
          ? ({
              running: "进程运行中",
              stopped: "已停服",
              starting: "正在启动",
              stopping: "正在停止",
              unknown: "进程状态未知",
            }[value.state] ?? "进程状态未知")
          : "连接中断 · 状态未知",
      ),
    );
    const last = panelObservations.get(id);
    stamp.textContent = last
      ? (value ? "确认于 " : "上次确认：") + when(last.observedAt)
      : "尚未取得面板状态。";
    if (value?.online != null)
      state.append(el("span", value.online + " 人在线"));
    commands.replaceChildren();
    commands.append(taskButton(value ? "刷新状态" : "重新连接", refresh));
    if (
      !value ||
      !current.power ||
      writing ||
      pending ||
      !["stopped", "running"].includes(value.state)
    )
      return;
    for (const action of value.state === "stopped"
      ? ["start"]
      : ["restart", "stop"]) {
      if (
        deniedPower.has(id + "|" + action) ||
        (value.actions && !value.actions.includes(action))
      )
        continue;
      const label = { start: "启动", restart: "重启", stop: "停止" }[action];
      commands.append(
        taskButton(
          label + "这台游戏服",
          async () => {
            if (
              action !== "start" &&
              !(await confirmPanelAction(view, label, current.name))
            )
              return;
            if (!view.isConnected || writing || pending) return;
            writing = true;
            paint(value);
            feedback.textContent = "正在向面板提交…";
            try {
              await rpc("panelPower", { id, action, requestId: intent() });
              if (!view.isConnected) return;
              pending = { action, state: value.state, at: Date.now() };
              feedback.textContent = "面板已接受请求，等待进程状态更新。";
            } catch (e) {
              if (/403/.test(e.message)) deniedPower.add(id + "|" + action);
              if (view.isConnected) feedback.textContent = e.message;
            } finally {
              writing = false;
              if (view.isConnected) await refresh();
            }
          },
          action === "start",
        ),
      );
    }
  }
  let log, readFile;
  if (section === "logs") {
    const file = current.provider === "pterodactyl";
    const panel = group(view, file ? "logs/latest.log" : "面板最近输出");
    log = el(
      "pre",
      file
        ? "手动读取 logs/latest.log 末尾，单次文件上限 2 MiB。大日志请在原面板查看。"
        : "正在读取…",
      "panel-output",
    );
    if (file) {
      readFile = taskButton("读取日志文件", async () => {
        const output = await rpc("panelLog", { id });
        if (log.isConnected) log.textContent = output || "文件为空。";
      });
      readFile.hidden = true;
      panel.append(readFile);
    }
    panel.append(log);
  }
  async function refresh() {
    if (reading || writing || !view.isConnected) return;
    reading = true;
    try {
      const observed = await rpc("panelStatus", { id });
      if (turn !== epoch) return;
      panelObservations.set(id, observed);
      if (current.provider === "pterodactyl") {
        current.canReadFile = observed.canLog;
        const configTab = document.querySelector(
          'aside [data-panel-page="config"]',
        );
        if (configTab) configTab.hidden = !current.canReadFile;
      }
      if (
        pending &&
        (pending.state !== observed.state || Date.now() - pending.at >= 15000)
      ) {
        feedback.textContent =
          pending.state !== observed.state
            ? "已观察到进程状态变化。"
            : "面板已接受，但未观察到状态转换。可查看终端核对；不会自动重发。";
        pending = null;
      }
      paint(observed);
      if (current.provider === "pterodactyl" && log) {
        readFile.hidden = !observed.canLog;
        if (!observed.canLog)
          log.textContent = "面板账号未授予日志文件读取权限。";
      }
      if (log && current.provider !== "pterodactyl") {
        try {
          const output = await rpc("panelLog", { id });
          if (log.isConnected) log.textContent = output || "面板尚无输出。";
        } catch (e) {
          if (log.isConnected) log.textContent = "未能读取日志：" + e.message;
        }
      }
    } catch (e) {
      if (turn === epoch) {
        paint(null);
        if (readFile) readFile.hidden = true;
        feedback.textContent = e.message;
        if (log) log.textContent = "连接中断，暂不能读取新输出。";
      }
    } finally {
      reading = false;
    }
  }
  header.append(feedback);
  if (!current.power) header.append(el("small", "此连接为只读。"));
  if (section !== "logs") {
    const admin = inlineAction(view, "管理这条面板连接");
    admin.append(el("p", "移除本地连接不会停服，也不会删除远端文件。"));
    if (current.instance) {
      const renew = inlineAction(admin, "更新密钥与操作权限");
      const secret = inputText(renew, "新的面板 API 密钥");
      secret.type = "password";
      secret.autocomplete = "off";
      const power = el("input");
      power.type = "checkbox";
      power.checked = current.power;
      const backupGrant=panelBackupGrant(current.backupWrite);
      const label = el("label", null, "toggle");
      label.append(power, document.createTextNode("允许启停这台实例"));
      renew.append(
        label, backupGrant.label,
        taskButton("验证并保存", async () => {
          if (!secret.value.trim()) throw Error("请输入用于这台面板的密钥。");
          const result = await rpc("panelConnect", {
            provider: current.provider,
            base: current.root,
            daemon: current.daemon,
            instance: current.instance,
            key: secret.value,
            power: power.checked,
            backupWrite:backupGrant.input.checked,
          });
          secret.value = "";
          if (!view.isConnected) return;
          for (const action of ["start", "stop", "restart"])
            deniedPower.delete(id + "|" + action);
          await listServers(result.id);
          await show("overview");
        }),
      );
    }
    admin.append(
      taskButton("移除此连接", async () => {
        await rpc("panelForget", { id });
        panelObservations.delete(id);
        for (const action of ["start", "stop", "restart"])
          deniedPower.delete(id + "|" + action);
        await listServers("");
        await show("servers");
      }),
    );
  }
  await refresh();
  async function poll() {
    if (turn !== epoch) return;
    if (!document.hidden) await refresh();
    if (turn === epoch) dashboardTimer = setTimeout(poll, 4000);
  }
  if (turn === epoch) dashboardTimer = setTimeout(poll, 4000);
}
function confirmPanelAction(view, label, name) {
  return new Promise((resolve) => {
    const dialog = el("dialog", null, "rollback-dialog"),
      title = el("h2", label + "「" + name + "」？");
    dialog.setAttribute("aria-label", title.textContent);
    const cancel = buttonElement("取消"),
      ok = buttonElement("确认" + label);
    cancel.onclick = () => dialog.close();
    ok.onclick = () => dialog.close("yes");
    dialog.append(title, el("p", "只对这个游戏实例生效，不会重启云主机。"));
    row(dialog, cancel, ok);
    dialog.addEventListener(
      "close",
      () => {
        resolve(dialog.returnValue === "yes");
        dialog.remove();
      },
      { once: true },
    );
    view.append(dialog);
    dialog.showModal();
    cancel.focus();
  });
}

async function renderPanelConfig(view, current) {
  const box = group(view, "server.properties");
  const message = el("p", "正在从面板读取配置…");
  message.setAttribute("role", "status");
  const content = el("div");
  box.append(message, content);
  async function readConfig() {
    content.replaceChildren();
    try {
      const file = await rpc("panelConfig", { id: current.id });
      if (!box.isConnected) return;
      message.textContent = "来自远程实例 · 只读，不会写回服务器";
      const summary = safeConfigPreview(
        file.text,
        "没有可直接摘要的字段，可按需查看原文。",
      );
      content.append(el("pre", summary));
      const raw = fold(content, "查看完整原文（可能含私密字段）");
      raw.addEventListener("toggle", () => {
        if (raw.open && !raw.querySelector("pre"))
          raw.append(el("pre", file.text));
        else if (!raw.open) raw.querySelector("pre")?.remove();
      });
      row(
        content,
        taskButton("重新读取配置", readConfig),
        taskButton("另存文本到此电脑…", async () => {
          const folder = await rpc("pick", { kind: "folder" });
          if (!folder || !content.isConnected) return;
          const result = await rpc("panelSaveConfig", {
            id: current.id,
            folder,
            sha256: file.sha256,
          });
          if (box.isConnected)
            message.textContent =
              "已核对面板返回的文本，并以 UTF-8 保存到 " +
              result.destination +
              "。远端未更改。";
        }),
      );
    } catch (e) {
      if (box.isConnected) {
        message.textContent = e.message;
        content.append(taskButton("重试读取", readConfig));
      }
    }
  }
  await readConfig();
}

function panelBackupGrant(allowed=false){
  const input=el("input");input.type="checkbox";input.checked=!!allowed;
  const label=el("label",null,"toggle");label.append(input,document.createTextNode("允许在此实例创建面板备份或 ZIP 归档"));
  return {input,label};
}
