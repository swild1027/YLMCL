// An action reveals its own form. Closing it does not discard the form's draft.
function inlineAction(parent, label, help) {
  const trigger = buttonElement(label, false, help);
  trigger.classList.add("inline-action");
  const body = el("section", null, "action-form");
  body.hidden = true;
  body.id = "form-" + intent();
  trigger.setAttribute("aria-controls", body.id);
  trigger.setAttribute("aria-expanded", "false");
  trigger.onclick = () => {
    body.hidden = !body.hidden;
    trigger.setAttribute("aria-expanded", String(!body.hidden));
    body.dispatchEvent(new Event("action-open"));
  };
  parent.append(trigger, body);
  return body;
}

function renderRecentOutput(parent, id) {
  const body = el("div", "正在读取输出…", "observations");
  parent.append(body);
  let previous;
  async function read() {
    if (!body.isConnected) return;
    try {
      const batch = await rpc("logTail", { id });
      if (!body.isConnected) return;
      const lines = batch.lines;
      const key = JSON.stringify([batch.cursor, lines.at(-1)]);
      if (previous !== key) {
        previous = key;
        body.replaceChildren();
        if (!lines.length)
          body.append(el("p", "本次管理会话还没有服务端输出。"));
        const indices = lines.map((_, i) => i);
        // Preserve a recent warning even if normal chatter has already followed it.
        const items = indices.slice(-3);
        const warning = indices.findLast(
          (i) => batch.channels?.[i] === "warning",
        );
        if (warning != null && !items.includes(warning)) items.unshift(warning);
        for (const i of items.reverse()) {
          const line = terminalLineText(lines[i]);
          const b = taskButton("", () =>
            openFromOverview("logs", {
              evidence: lines
                .slice(Math.max(0, i - 2), i + 3)
                .map(terminalLineText),
              selected: Math.min(i, 2),
            }),
          );
          b.className = "observation";
          const isWarning = batch.channels?.[i] === "warning";
          b.append(
            el("small", isWarning ? "警告 / 错误" : "输出"),
            el("span", line),
            el("small", "查看上下文 →"),
          );
          if (isWarning) b.dataset.warning = "true";
          body.append(b);
        }
      }
    } catch (e) {
      if (body.isConnected) {
        previous = undefined;
        body.textContent = "输出暂不可用：" + e.message;
      }
    }
    if (body.isConnected) logTimer = setTimeout(read, 5000);
  }
  return read();
}

function terminalLineText(raw) {
  return terminalLine(raw, {}, "").plain;
}

function renderPlayers(view, status) {
  const id = server,
    box = group(view, "在线玩家");
  const result = el("div", null, "player-response");
  result.setAttribute("role", "status");
  const ready = status.state === "running";
  result.textContent = ready
    ? "查询此刻的名单，不会离开本页。"
    : "服务器就绪后可查询在线玩家。";
  const query = taskButton("查询在线玩家", async () => {
    result.textContent = "等待这台服回应…";
    let cursor = (await rpc("logTail", { id })).cursor;
    if (!result.isConnected) return;
    await rpc("command", { id, line: "list" });
    for (let n = 0; n < 12 && result.isConnected; n++) {
      if (n) await new Promise((resolve) => setTimeout(resolve, 350));
      if (!result.isConnected) return;
      const batch = await rpc("logTail", { id, cursor });
      if (!result.isConnected) return;
      if (batch.reset) break;
      cursor = batch.cursor;
      for (const [index, raw] of batch.lines.entries()) {
        if (["chat", "warning"].includes(batch.channels?.[index])) continue;
        const match = terminalLineText(raw).match(
          /^(?:\[[^\]\r\n]+\]\s*)*:?\s*There are (\d+) of a max(?:imum)? of (\d+) players online\s*:\s*(.*)$/i,
        );
        if (!match) continue;
        result.replaceChildren(
          el("strong", match[1] + " / " + match[2] + " 人在线"),
        );
        if (match[3]) result.append(el("p", match[3]));
        return;
      }
    }
    if (result.isConnected) {
      result.replaceChildren(
        el("p", "没有读到可识别的名单，人数未知。"),
        taskButton("查看终端输出", () => show("logs")),
      );
    }
  });
  query.disabled = !ready;
  box.append(result, query);
}
