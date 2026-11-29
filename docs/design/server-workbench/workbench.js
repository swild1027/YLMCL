"use strict";
const $ = (selector) => document.querySelector(selector);
const identities = {
  river: {
    title: "河谷生存",
    role: "正式服",
    changes: ["领地工具 2.1 → 2.2", "服务器说明改为「秋季开荒」"],
    players: 2,
  },
  bench: {
    title: "插件试验服",
    role: "测试副本",
    changes: ["服务器说明改为「插件试验中」"],
    players: 0,
  },
};
function fresh(id) {
  return {
    rev: 1,
    players: identities[id].players,
    observedAt: "20:55",
    running: true,
    changes: [...identities[id].changes],
    review: null,
    result: null,
    message: "",
  };
}
const state = new Map(Object.keys(identities).map((id) => [id, fresh(id)]));
let current = "river",
  snap = "rail";
const named = { rail: "铁路线通车前", update: "领地插件更新前" };
const prepared = new Set();
function element(tag, text, cls) {
  const node = document.createElement(tag);
  node.textContent = text;
  if (cls) node.className = cls;
  return node;
}
function button(title, act, primary = false) {
  const b = element("button", title, primary ? "primary" : "");
  b.type = "button";
  b.dataset.act = act;
  return b;
}
function list(tag, lines) {
  const node = document.createElement(tag);
  for (const line of lines) node.append(element("li", line));
  return node;
}
function announce(message) {
  $("#announcement").textContent = message;
}
function route() {
  const [path, query = ""] = location.hash.slice(1).split("?");
  const name = ["current", "maintenance", "restore"].includes(path)
    ? path
    : "current";
  for (const section of document.querySelectorAll(".chapter"))
    section.hidden = section.id !== name;
  for (const link of document.querySelectorAll(".chapters a")) {
    if (link.hash === "#" + name) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  if (name === "maintenance") {
    const requested = new URLSearchParams(query).get("server");
    if (requested !== null) current = state.has(requested) ? requested : "";
    $("#server").value = current;
    drawPlan();
  }
  if (name === "restore") drawScope();
}
function drawPlan(focus = false) {
  const panel = $("#plan");
  panel.replaceChildren();
  const own = identities[current],
    s = state.get(current);
  $("#restart-study").disabled = !s;
  $("#outcome").disabled = !s || Boolean(s.result);
  $('#outcome option[value="arrival"]').disabled = !s?.running;
  if (!s) {
    panel.append(
      element("h2", "请选择要管理的服务器"),
      element("p", "先在上方选中一台服，才能查看它的维护草稿。"),
    );
  } else {
    panel.append(element("h2", own.title + " · " + own.role));
    const running = s.running ? "运行中" : "已停服";
    panel.append(
      element(
        "p",
        running +
          " · " +
          (!s.running
            ? "当前没有运行中的服务端"
            : s.players === null
              ? "本次启动后尚未查询人数"
              : s.observedAt + " 查询到 " + s.players + " 人在线"),
        "statusline",
      ),
    );
    if (s.message) panel.append(element("p", s.message, "notice"));
    if (s.result) {
      panel.append(
        element("h3", "本次维护记录"),
        list("ol", s.result),
        element(
          "p",
          current === "river"
            ? "服务器已报告启动就绪。领地保护是否生效，留给服主在游戏中核对。"
            : "服务器已报告启动就绪，新说明的实际显示仍待核对。",
        ),
      );
    } else {
      const parts = element(
        "div",
        "",
        s.review ? "plan-parts reviewing" : "plan-parts",
      );
      const changes = element("div", "");
      changes.append(
        element("h3", "下次维护草稿 · 第 " + s.rev + " 版"),
        list("ul", s.changes),
      );
      parts.append(changes);
      panel.append(parts);
      if (!s.review) panel.append(button("预览这次维护", "review", true));
      else {
        const steps = s.running
          ? ["通知服内玩家，保存并停服"]
          : ["确认服务器已停止"];
        steps.push(
          "建立维护前备份",
          "应用这份草稿",
          "重新启动，等待服务端回执",
        );
        const sequence = element("div", "");
        sequence.append(element("h3", "确认后依次执行"), list("ol", steps));
        parts.append(sequence);
        if (s.players > 0 && s.running)
          panel.append(
            element(
              "p",
              "上次查询有 " +
                s.players +
                " 人在线。停服会中断仍在玩的玩家，可以等会儿再来。",
              "notice",
            ),
          );
        const controls = element("div", "", "controls");
        const apply = button("确认维护（演示）", "apply", true);
        if (current === "bench") {
          const label = element("label", "", "external-review");
          const check = document.createElement("input");
          check.type = "checkbox";
          apply.disabled = true;
          check.addEventListener("change", () => {
            apply.disabled = !check.checked;
          });
          label.append(
            check,
            "已核对本测试副本的插件数据库和其他外部服务已隔离",
          );
          panel.append(label);
        }
        controls.append(button("先留着草稿", "later"), apply);
        panel.append(controls);
      }
    }
  }
  if (focus) panel.focus({ preventScroll: true });
}
$("#plan").addEventListener("click", (e) => {
  const act = e.target.closest("button")?.dataset.act;
  const s = state.get(current);
  if (!act || !s || s.result) return;
  if (act === "review") {
    s.review = { server: current, rev: s.rev, players: s.players };
    s.message = "";
  } else if (act === "later") {
    s.review = null;
    s.message = "草稿已保留，尚未执行维护。";
  } else if (act === "apply" && s.review) {
    const outcome = $("#outcome").value;
    $("#outcome").value = "ok";
    if (outcome === "edit") {
      s.rev++;
      s.changes.push("服主刚追加了一条配置改动（第 " + s.rev + " 版）");
    }
    if (outcome === "arrival" && s.running) {
      s.players++;
      s.observedAt = "21:01";
    }
    if (s.review.server !== current || s.review.rev !== s.rev) {
      s.message = "预览之后草稿变了。请重看最新内容，尚未执行维护。";
    } else if (s.review.players !== s.players) {
      s.message = "刚又有玩家进入。请按最新人数重新决定，服务器仍在运行。";
    } else if (outcome === "disk") {
      s.running = false;
      s.players = null;
      s.message =
        "服务器已停止。维护前备份失败，草稿尚未应用。腾出空间后可以重新预览。";
    } else {
      s.result = [
        s.running ? "服务端已正常停服" : "服务端已停止",
        "维护前备份已完成",
        "第 " + s.rev + " 版草稿已应用",
        "已收到本次启动就绪回执",
      ];
      s.running = true;
      s.players = null;
      s.message = "";
    }
    s.review = null;
  }
  drawPlan(true);
  announce(
    s.message || (s.result ? "已生成本次示例维护记录。" : "已打开维护预览。"),
  );
});
$("#server").addEventListener("change", (e) => {
  const prior = state.get(current);
  if (prior) prior.review = null;
  current = e.target.value;
  $("#outcome").value = "ok";
  const fragment = "#maintenance?" + new URLSearchParams({ server: current });
  location.hash = fragment;
  drawPlan();
});
$("#restart-study").addEventListener("click", () => {
  if (!state.has(current)) return;
  state.set(current, fresh(current));
  $("#outcome").value = "ok";
  drawPlan(true);
  announce("这台示例服已重置。");
});
function drawScope() {
  const detail = $("#scope-detail"),
    mode = $("#scope").value;
  detail.replaceChildren(element("h2", named[snap]));
  for (const b of document.querySelectorAll("[data-snap]"))
    b.setAttribute("aria-pressed", String(b.dataset.snap === snap));
  if (mode === "copy") {
    detail.append(
      element("p", "把这份备份放进新的独立目录。正式服继续使用现在的世界。"),
    );
    if (!prepared.has(snap)) {
      detail.append(
        element(
          "p",
          "准备一台停止的本机测试服，使用独立目录和端口。启动前要核对插件连接的数据库与外部服务。",
        ),
        button("准备独立副本（演示）", "copy", true),
      );
    } else {
      detail.append(
        element(
          "p",
          "独立副本已准备，尚未启动。正式世界没有写入。",
          "statusline",
        ),
        element(
          "p",
          "下一步由服主核对外部连接，再进副本看看当时的铁路、箱子和插件。",
        ),
      );
    }
  } else if (mode === "terrain") {
    detail.append(
      element("h3", "预览可能受影响的内容"),
      list("ul", [
        "识别到的世界区块、实体和兴趣点会回到备份时刻。新生成且属于被替换目录的区块也可能消失。",
        "玩家背包、进度和统计保持当前状态。箱子会随区块回去，刚从箱子拿出的物品可能在两处同时出现。",
        "插件的外部数据库有自己的时间。正式执行前要停服、重读范围并先保存当前状态。",
      ]),
    );
  } else {
    detail.append(
      element("h3", "预览可能受影响的内容"),
      list("ul", [
        "只覆写选中备份列入本次范围的配置和 Mod 文件。",
        "世界和玩家背包保持当前状态。未列入范围的文件保留，插件外部数据另行核对。",
        "正式执行前要停服，核对实际文件清单，再保存一份当前状态。",
      ]),
    );
  }
}
$("#scope-detail").addEventListener("click", (e) => {
  if (
    e.target.closest("button")?.dataset.act !== "copy" ||
    $("#scope").value !== "copy"
  )
    return;
  prepared.add(snap);
  drawScope();
  $("#scope").focus();
  announce("示例副本已准备，尚未启动。");
});
for (const b of document.querySelectorAll("[data-snap]"))
  b.addEventListener("click", () => {
    snap = b.dataset.snap;
    drawScope();
  });
$("#scope").addEventListener("change", drawScope);
const pictures = {
  dashboard: ["current-dashboard.png", "控制面板"],
  backups: ["current-backups.png", "时光机备份"],
};
for (const b of document.querySelectorAll("[data-picture]"))
  b.addEventListener("click", () => {
    const [file, name] = pictures[b.dataset.picture];
    $("#picture").src = file;
    $("#picture").alt = name + "现有界面，左栏保留五个管理入口";
    $("#picture-caption").textContent = name + " · 当前界面";
    $("#picture-link").href = file;
    for (const item of document.querySelectorAll("[data-picture]"))
      item.setAttribute("aria-pressed", String(item === b));
  });
window.addEventListener("hashchange", () => {
  const previous = state.get(current);
  if (previous) previous.review = null;
  route();
  document
    .querySelector(".chapter:not([hidden])")
    ?.focus({ preventScroll: true });
});
route();
