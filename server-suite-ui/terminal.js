const terminalColors = [
  "#30363d",
  "#f97583",
  "#86d396",
  "#e6bf75",
  "#80b4ff",
  "#d2a8ff",
  "#78d8dd",
  "#d9e0e7",
  "#8b949e",
  "#ff9a9f",
  "#a2efad",
  "#ffe19b",
  "#a5cbff",
  "#e5c5ff",
  "#a0eff3",
  "#f8fafc",
];
const controlSequences =
  /\x1b\[[0-?]*[ -/]*[@-~]|\x1b[\]PX^_][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-_]/g;
const terminalHistory = new Map();

function terminalColor(index) {
  if (index < 16) return terminalColors[index];
  if (index >= 232) {
    const gray = 8 + (index - 232) * 10;
    return `rgb(${gray} ${gray} ${gray})`;
  }
  const cube = index - 16;
  const channel = (value) => (value ? 55 + value * 40 : 0);
  return `rgb(${channel(Math.floor(cube / 36))} ${channel(Math.floor(cube / 6) % 6)} ${channel(cube % 6)})`;
}

function terminalLine(raw, state, channel) {
  const spans = [];
  let start = 0;
  for (const match of raw.matchAll(controlSequences)) {
    if (match.index > start)
      spans.push({ text: raw.slice(start, match.index), ...state });
    start = match.index + match[0].length;
    const parameters = /^\x1b\[([0-9;]*)m$/.exec(match[0]);
    if (!parameters) continue;
    const codes = parameters[1].split(";").map(Number);
    for (let i = 0; i < codes.length; i++) {
      const code = codes[i];
      if (code === 0)
        Object.assign(state, {
          color: "",
          backgroundColor: "",
          bold: false,
          underline: false,
          italic: false,
          dim: false,
          reverse: false,
        });
      else if (code === 1 || code === 22) state.bold = code === 1;
      if (code === 2 || code === 22) state.dim = code === 2;
      if (code === 3 || code === 23) state.italic = code === 3;
      if (code === 4 || code === 24) state.underline = code === 4;
      if (code === 7 || code === 27) state.reverse = code === 7;
      if (code === 39) state.color = "";
      if (code === 49) state.backgroundColor = "";
      if (code >= 30 && code <= 37) state.color = terminalColors[code - 30];
      if (code >= 90 && code <= 97) state.color = terminalColors[code - 82];
      if (code >= 40 && code <= 47)
        state.backgroundColor = terminalColors[code - 40];
      if (code >= 100 && code <= 107)
        state.backgroundColor = terminalColors[code - 92];
      if (code !== 38 && code !== 48) continue;
      const kind = codes[++i];
      const count = kind === 5 ? 1 : kind === 2 ? 3 : 0;
      const values = codes.slice(i + 1, i + count + 1);
      i += count;
      if (
        count &&
        values.length === count &&
        values.every((value) => value >= 0 && value <= 255)
      )
        state[code === 38 ? "color" : "backgroundColor"] =
          count === 1 ? terminalColor(values[0]) : `rgb(${values.join(" ")})`;
    }
  }
  if (start < raw.length) spans.push({ text: raw.slice(start), ...state });
  const plain = spans.map(({ text }) => text).join("");
  return { plain, spans, chat: channel === "chat", warning: channel === "warning" };
}

function terminalRow(line) {
  const row = el("span", null, "terminal-line");
  for (const style of line.spans) {
    if (
      !style.color &&
      !style.backgroundColor &&
      !style.bold &&
      !style.underline &&
      !style.italic &&
      !style.dim &&
      !style.reverse
    ) {
      row.append(document.createTextNode(style.text));
      continue;
    }
    const span = el("span", style.text);
    span.style.color = style.reverse
      ? style.backgroundColor || "#101216"
      : style.color || "";
    span.style.backgroundColor = style.reverse
      ? style.color || "#d9e0e7"
      : style.backgroundColor || "";
    span.classList.toggle("terminal-bold", !!style.bold);
    span.classList.toggle("terminal-underline", !!style.underline);
    span.classList.toggle("terminal-italic", !!style.italic);
    span.classList.toggle("terminal-dim", !!style.dim);
    row.append(span);
  }
  return row;
}

function updateTpsWarning(warning, telemetry) {
  const low = telemetry?.lowTps === true && Number.isFinite(telemetry.tps);
  warning.hidden = !low;
  const text = low
    ? `TPS 持续低于 15（${telemetry.tps}）。请检查实体密度、漏斗或红石装置。`
    : "";
  if (warning.textContent !== text) warning.textContent = text;
}

async function renderTerminal(view, turn, status) {
  const id = server;
  if (returnContext?.evidence) {
    const detail = group(view,"选中输出的上下文");
    detail.classList.add("event-context");
    for (const [offset, text] of returnContext.evidence.entries()) {
      const line = el("pre",text);
      if (offset === returnContext.selected) line.className = "selected-line";
      detail.append(line);
    }
  }
  const panel = group(view, "服务端终端");
  panel.classList.add("terminal-panel");
  const warning = el("p", "", "tps-warning");
  warning.setAttribute("role", "alert");
  const header = el("div", null, "terminal-header");
  header.append(panel.querySelector("h2"), warning);
  panel.prepend(header);
  updateTpsWarning(warning, status.telemetry);
  const controls = row(panel);
  const tabBar = el("div", null, "terminal-tabs");
  tabBar.setAttribute("aria-label", "日志频道");
  tabBar.setAttribute("role", "group");
  let channel = "all";
  const tabs = [
    ["all", "全部日志"],
    ["chat", "玩家聊天"],
    ["warning", "警告与报错"],
  ].map(([key, title]) => {
    const tab = buttonElement(title);
    tab.setAttribute("aria-pressed", String(key === channel));
    tab.onclick = () => {
      channel = key;
      for (const [name, button] of tabs)
        button.setAttribute("aria-pressed", String(name === channel));
      render();
    };
    tabBar.append(tab);
    return [key, tab];
  });
  controls.append(tabBar);
  const follow = el("input");
  follow.type = "checkbox";
  follow.checked = true;
  const label = el("label", null, "toggle");
  label.append(follow, document.createTextNode("跟随最新输出"));
  controls.append(label);
  const query = field(panel, "查找日志", "logSearch");
  const out = el("pre", null, "raw-terminal");
  out.setAttribute("aria-label", "服务端输出");
  out.tabIndex = 0;
  const empty = el("span", "等待服务端输出", "terminal-empty");
  empty.setAttribute("role", "status");
  out.append(empty);
  panel.append(out);
  const archive = el("details", null, "raw-transcript");
  const files = el("div");
  archive.append(el("summary", "原始 stdout / stderr 日志"), files);
  archive.hidden = true;
  panel.append(archive);
  const captureError = el("p", "", "terminal-error");
  captureError.setAttribute("role", "status");
  panel.append(captureError);
  let reading = false;
  let cursor = null;
  let cache = [];
  let ansiState = {};
  let search = query.value.trim().toLowerCase();
  let lastPaths;
  const lines = el("span", null, "terminal-rows");
  out.append(lines);
  const rows = viewportRows(out, lines, 21, terminalRow, true);
  function followTail() {
    if (follow.checked && !rows.pinned) out.scrollTop = out.scrollHeight;
  }
  function render() {
    const visible = cache.filter(line => (channel === "all" || line[channel]) &&
      (!search || line.plain.toLowerCase().includes(search)));
    empty.hidden = visible.length > 0;
    empty.textContent = search || channel !== "all" ? "没有匹配的日志" : "等待服务端输出";
    rows.update(visible);
    followTail();
  }
  query.addEventListener("input", () => {
    search = query.value.trim().toLowerCase();
    render();
  });
  follow.onchange = followTail;
  let intervalMs = 250;
  const refresh = async () => {
    if (reading || document.hidden) return;
    reading = true;
    try {
      const batch = await rpc("logTail", { id, cursor });
      if (turn !== epoch) return;
      cursor = batch.cursor;
      intervalMs = batch.lines.length ? 33 : Math.min(intervalMs * 2, 2500);
      updateTpsWarning(warning, batch.telemetry);
      const pathKey = JSON.stringify(batch.rawLogs);
      if (pathKey !== lastPaths) {
        lastPaths = pathKey;
        archive.hidden = !batch.rawLogs;
        if (batch.rawLogs)
          files.replaceChildren(...batch.rawLogs.map((path) => el("p", path)));
      }
      if (captureError.textContent !== (batch.captureError || ""))
        captureError.textContent = batch.captureError || "";
      if (batch.reset) {
        cache = [];
        ansiState = {};

      }
      if (!batch.reset && !batch.lines.length) return;
      batch.lines.forEach((raw, index) => {
        cache.push(terminalLine(raw, ansiState, batch.channels[index]));
      });
      if (cache.length > 1000) cache.splice(0, cache.length - 1000);
      render();
    } finally {
      reading = false;
    }
  };
  const refreshSafely = () =>
    refresh().catch((error) => {
      if (turn === epoch) note(error.message);
    });
  const [prefs] = await Promise.all([
    rpc("preferences", { id }),
    refreshSafely(),
  ]);
  if (turn !== epoch) return;
  // An invisible terminal has no observer. Its cursor retrieves the missed tail on return.
  let timer;
  let refreshing = false;
  function schedule(delay = intervalMs) {
    clearTimeout(timer);
    if (turn !== epoch || document.hidden || refreshing) return;
    timer = setTimeout(async () => {
      refreshing = true;
      try { await refreshSafely(); }
      finally { refreshing = false; schedule(); }
    }, delay);
  }
  const onVisibility = () => schedule(0);
  document.addEventListener("visibilitychange", onVisibility);
  releasePage = () => {
    clearTimeout(timer);
    document.removeEventListener("visibilitychange", onVisibility);
  };
  schedule();
  const cmd = field(panel, "发送控制台命令", "cmd");
  cmd.autocomplete = "off";
  const history = terminalHistory.get(id) ?? [];
  terminalHistory.set(id, history);
  let index = history.length;
  let scratch = cmd.value;
  const actions = row(
    panel,
    ...prefs.commands.map((command) =>
      button(command, () => {
        cmd.value = command;
        cmd.oninput();
        index = history.length;
        scratch = command;
        cmd.focus();
      }),
    ),
  );
  const send = button(
    "发送",
    async () => {
      const line = cmd.value;
      if (!line.trim()) return;
      await rpc("command", { id, line });
      if (history.at(-1) !== line) history.push(line);
      if (history.length > 50) history.shift();
      scratch = "";
      index = history.length;
      if (cmd.value === line) cmd.value = "";
      cmd.oninput();
      await refreshSafely();
    },
    true,
  );
  actions.append(send);
  panel.append(archive, captureError);
  cmd.addEventListener("input", () => {
    index = history.length;
    scratch = cmd.value;
  });
  cmd.addEventListener("keydown", (event) => {
    if (event.isComposing) return;
    if (event.key === "Enter") {
      event.preventDefault();
      send.click();
      return;
    }
    if (
      !history.length ||
      (event.key !== "ArrowUp" && event.key !== "ArrowDown")
    )
      return;
    event.preventDefault();
    if (index === history.length) scratch = cmd.value;
    index = Math.max(
      0,
      Math.min(history.length, index + (event.key === "ArrowUp" ? -1 : 1)),
    );
    cmd.value = history[index] ?? scratch;
    cmd.oninput();
    cmd.setSelectionRange(cmd.value.length, cmd.value.length);
  });
}
