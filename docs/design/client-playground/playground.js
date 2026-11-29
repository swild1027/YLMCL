"use strict";

// This standalone interaction study uses fictional games and in-memory records only.
const asset = "../../../frontend/src/assets/";
const resources = [
  {
    id: "trail",
    name: "营火路标",
    kind: "模组",
    art: "crafting_table.png",
    description: "在岔路口留下标记，天黑也找得到营地。",
  },
  {
    id: "light",
    name: "河谷柔光",
    kind: "光影",
    art: "sand.png",
    description: "试一试清晨的光照在河面上的样子。",
  },
  {
    id: "ruler",
    name: "木匠的尺",
    kind: "模组",
    art: "Anvil.png",
    description: "搭桥时量好两端距离，再决定要带多少木头。",
  },
  {
    id: "stone",
    name: "晴日方石",
    kind: "材质包",
    art: "Grass.png",
    description: "给石墙换一组更清浅的纹理。",
  },
];
const originalRun = {
  id: "forest-previous",
  time: "昨天 21:14",
  state: "finished",
  java: "21",
  materials: ["林地小地图"],
};
const previousFailure = {
  id: "forest-evening",
  time: "今天 20:36",
  state: "early",
  java: "21",
  materials: ["林地小地图", "竹林音景"],
};
const latestRun = {
  id: "forest-latest",
  time: "今天 20:39",
  state: "finished",
  java: "21",
  materials: ["林地小地图", "竹林音景"],
};
const games = [
  {
    id: "forest",
    name: "林间生存",
    version: "1.21.1 · Fabric",
    note: "下次把河上的木桥接到村庄。",
    saved: new Set(["trail"]),
    materials: ["林地小地图", "竹林音景"],
    runs: [latestRun, previousFailure, originalRun],
  },
  {
    id: "valley",
    name: "河谷手记",
    version: "1.20.1 · 原版",
    note: "在河边给新家挑个位置。",
    saved: new Set(),
    materials: [],
    runs: [],
  },
];
let serial = 0;
const clientPages = [
  {
    id: "home",
    title: "开始游戏",
    scene: "home",
    sceneLabel: "首页启动",
    description:
      "从当前游戏开始玩、打开实例管理或导入整合包。便签和本次启动反馈的提案放在当前游戏旁。",
  },
  {
    id: "instances",
    title: "游戏实例",
    description:
      "在这里找回本机游戏、导入整合包、选择实例和管理每份游戏的设置与 Mod。",
  },
  {
    id: "download",
    title: "下载中心",
    scene: "discover",
    sceneLabel: "收藏与试玩",
    description:
      "原版游戏、模组、整合包、光影包、材质包、数据包和任务都在这里。「想试试」是资源列表里新增收藏动作的提案。",
  },
  {
    id: "java",
    title: "Java 环境",
    description:
      "在这里扫描、添加、下载 Java，也可以给每份游戏选版本。启动时缺 Java 的提示是一个就近处理的入口。",
  },
  {
    id: "tools",
    title: "运行与诊断",
    scene: "records",
    sceneLabel: "启动记录",
    description:
      "这里集中查看游戏的运行情况和日志。提案让玩家从刚才那次启动直接看到发生了什么。",
  },
  {
    id: "settings",
    title: "设置",
    description:
      "从侧栏底部进入设置，调整外观、版本隔离、游戏窗口出现后的行为和下载偏好。",
  },
];
const reference = document.querySelector("#reference");
const referenceNav = document.querySelector("#reference-nav");
const scenePicker = document.querySelector("#scene");
for (const page of clientPages) {
  const link = document.createElement("a");
  link.dataset.screen = page.id;
  link.textContent = page.title;
  referenceNav.append(link);
  if (page.scene) {
    scenePicker.add(
      new Option(page.title + " · " + page.sceneLabel, page.scene),
    );
  }
}
const show = document.querySelector("#page");
const gamePicker = document.querySelector("#game");
const scenario = document.querySelector("#scenario");
const advance = document.querySelector("#advance");
const sheet = document.querySelector("#sheet");
const sheetBody = document.querySelector("#sheet-body");
const announced = document.querySelector("#announce");
const homeRun = new Map();
let modalReturn;
let paintedHash;

const escape = (value) =>
  String(value).replace(
    /[&<>"']/g,
    (ch) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        ch
      ],
  );
const iconPaths = {
  play: '<path d="M7 4l13 8-13 8z"/>',
  bookmark: '<path d="M6 4h12v17l-6-4-6 4z"/>',
  check: '<path d="m4 12 5 5L20 6"/>',
};
function icon(name) {
  return (
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
    iconPaths[name] +
    "</svg>"
  );
}
function actionButton(
  action,
  label,
  kind = "secondary",
  key = "",
  symbol = "",
) {
  return (
    '<button type="button" class="' +
    kind +
    '" data-act="' +
    action +
    '" data-key="' +
    escape(key) +
    '">' +
    (symbol ? icon(symbol) : "") +
    escape(label) +
    "</button>"
  );
}
function route() {
  const [view, query = ""] = location.hash.slice(1).split("?");
  const params = new URLSearchParams(query);
  const owner = clientPages.find((page) => page.scene === view);
  return {
    view: owner?.scene ?? "client",
    page:
      owner ??
      clientPages.find((page) => page.id === params.get("screen")) ??
      clientPages[0],
    id: params.get("game") ?? "forest",
    run: params.get("run"),
  };
}
function referenceHash(screen, game, run) {
  const params = new URLSearchParams({ screen, game });
  if (screen === "tools" && run) params.set("run", run);
  return "#client?" + params;
}
function renderReference(page, game, run) {
  for (const link of referenceNav.children) {
    link.href = referenceHash(link.dataset.screen, game, run);
    if (link.dataset.screen === page.id)
      link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  const src = "current/" + page.id + ".png";
  const image = document.querySelector("#reference-image");
  image.alt = "当前客户端的「" + page.title + "」页面，左侧为完整侧栏。";
  image.src = src;
  document.querySelector("#reference-caption").textContent =
    page.title + " · 现有界面截图";
  document.querySelector("#original-image").href = src;
  document.querySelector("#reference-description").textContent =
    page.description;
  const tryScene = document.querySelector("#try-scene");
  tryScene.hidden = !page.scene;
  if (page.scene) {
    const params = new URLSearchParams({ game });
    if (page.id === "tools" && run) params.set("run", run);
    tryScene.href = "#" + page.scene + "?" + params;
    tryScene.textContent = "试用提案 · " + page.sceneLabel;
  }
}
function navigate(view, id, run) {
  const q = new URLSearchParams({ game: id });
  if (run) q.set("run", run);
  const hash = "#" + view + "?" + q;
  if (location.hash !== hash) location.hash = hash;
  paint(true);
}
function say(message) {
  announced.textContent = message;
}
function getGame(id) {
  return games.find((game) => game.id === id);
}
function getRun(game, id) {
  return game?.runs.find((attempt) => attempt.id === id);
}
function requiredJava(game) {
  return game.version.startsWith("1.20.") ? "17" : "21";
}
function currentHomeRun(game) {
  return getRun(game, homeRun.get(game.id));
}
const names = {
  missing: "需要运行环境",
  disk: "启动前停下",
  early: "窗口出现前退出",
  installing: "在准备运行环境",
  slow: "正在等游戏窗口",
  running: "游戏窗口已出现",
  finished: "正常退出",
};
const waitingStates = ["installing", "slow", "running"];
const interruptedStates = ["missing", "disk", "early"];
function copyFor(game, attempt) {
  const javaMajor = requiredJava(game);
  const texts = {
    missing: [
      "启动还差一个运行环境",
      "「" +
        game.name +
        "」需要 Java " +
        javaMajor +
        "，这台电脑上还没找到。点一下补齐，YLMCL 就会继续打开游戏。",
    ],
    disk: [
      "准备文件时，磁盘满了",
      "游戏还没打开。腾出一些空间后可以重试，本次没有游戏日志。",
    ],
    early: ["游戏窗口出现前就退出了", "这次记录里没有足够的信息说明原因。"],
    installing: [
      "正在准备 Java " + javaMajor,
      "完成后会接着打开这份游戏。你可以先去别处看看。",
    ],
    slow: [
      "正在等游戏窗口",
      "游戏程序已经启动，窗口还没出现。大整合包可能要多等一会儿。",
    ],
    running: ["游戏窗口已打开", ""],
    finished: ["游戏已正常退出", ""],
  };
  return texts[attempt.state];
}
function factText(game, attempt) {
  const javaMajor = requiredJava(game);
  return {
    missing: [
      "检查运行环境",
      "需要 Java " + javaMajor + "，本次没有选到合适的本机版本。",
      "尚未创建游戏进程。",
    ],
    disk: ["准备游戏文件", "系统报告磁盘空间不足。", "尚未创建游戏进程。"],
    early: ["等待游戏窗口", "游戏进程退出，退出码 1。", "没有记录到明确原因。"],
    installing: [
      "准备运行环境",
      "已提交 Java " + javaMajor + " 的下载。",
      "尚未收到安装完成回执。",
    ],
    slow: [
      "等待游戏窗口",
      "游戏程序已启动。",
      "最近一次输出：正在准备客户端资源。",
    ],
    running: ["游戏窗口出现", "已收到系统窗口可见回执。", "游戏程序仍在运行。"],
    finished: ["游戏退出", "游戏进程已结束，退出码 0。"],
  }[attempt.state];
}
function tone(attempt) {
  return interruptedStates.includes(attempt.state)
    ? "attention"
    : attempt.state === "finished" || attempt.state === "running"
      ? "good"
      : "";
}
function actions(game, attempt) {
  if (game.runs[0] !== attempt && interruptedStates.includes(attempt.state))
    return actionButton(
      "record",
      "查看最近一次启动",
      "primary",
      game.runs[0].id,
    );
  switch (attempt.state) {
    case "missing":
      return actionButton(
        "fix-java",
        "下载 Java " + requiredJava(game) + " 并继续",
        "primary",
        attempt.id,
      );
    case "disk":
      return actionButton("launch", "腾出空间后重新启动", "primary");
    case "early":
      return actionButton("launch", "重新启动", "primary");
    case "installing":
    case "slow":
      return actionButton("browse", "先去逛资源", "text-action");
    default:
      return "";
  }
}
function rowFor(attempt, selected = false) {
  return (
    '<li><button class="history-button" data-act="record" data-key="' +
    escape(attempt.id) +
    '"' +
    (selected ? ' aria-current="true"' : "") +
    '><span class="time">' +
    escape(attempt.time) +
    '</span><span class="outcome ' +
    tone(attempt) +
    '">' +
    escape(names[attempt.state]) +
    "</span></button></li>"
  );
}
function note(game) {
  if (!game.note) return actionButton("note", "写便签", "link");
  return (
    '<div class="note"><div class="note-head"><span>留给下次的自己</span>' +
    actionButton("note", "改便签", "link") +
    "</div><p>" +
    escape(game.note) +
    "</p></div>"
  );
}
function home(game) {
  const attempt = currentHomeRun(game);
  const [title, desc] = attempt ? copyFor(game, attempt) : [];
  const side = attempt
    ? "<h2>" +
      escape(title) +
      "</h2>" +
      (desc ? '<p class="panel-copy">' + escape(desc) + "</p>" : "") +
      (attempt.state === "running"
        ? ""
        : '<div class="actions">' +
          actions(game, attempt) +
          actionButton("record", "查看这次启动", "text-action", attempt.id) +
          "</div>")
    : note(game) +
      '<div class="actions">' +
      actionButton("launch", "启动游戏", "primary", "", "play") +
      (game.trialOf
        ? actionButton("original", "回到原来的游戏", "text-action")
        : "") +
      "</div>";
  const saved = resources.filter((x) => game.saved.has(x.id));
  return (
    '<div class="page-head"><h1>开始游戏</h1></div><section class="hero"><figure class="cover"><img alt="" src="' +
    asset +
    'taiga-valley.webp"><figcaption><h2>' +
    escape(game.name) +
    "</h2><p>Minecraft " +
    escape(game.version) +
    '</p></figcaption></figure><div class="play-side">' +
    side +
    "</div></section>" +
    (attempt
      ? '<section class="saved-note">' + note(game) + "</section>"
      : "") +
    '<section class="home-saved"><div class="section-head"><h2>想试试</h2>' +
    actionButton("browse", "去找资源", "link") +
    "</div>" +
    (saved.length
      ? '<ul class="list">' +
        saved
          .map(
            (x) =>
              '<li class="suggestion"><img src="' +
              asset +
              "covers/" +
              x.art +
              '" alt=""><div><strong>' +
              escape(x.name) +
              '</strong><p class="meta">' +
              escape(x.kind) +
              "</p></div></li>",
          )
          .join("") +
        "</ul>"
      : '<p class="empty">逛资源时可以先记下喜欢的东西。</p>') +
    "</section>"
  );
}
function resourceReason(game, x) {
  if (x.kind === "模组" && !game.version.includes("Fabric"))
    return "这个版本需要 Fabric";
  if (x.kind === "光影") return "还需确认光影引擎";
  return "";
}
function discover(game) {
  const list = resources
    .map(
      (x) =>
        '<li class="resource"><img src="' +
        asset +
        "covers/" +
        x.art +
        '" alt=""><div><h3>' +
        x.name +
        "</h3><p>" +
        x.description +
        '</p><span class="meta">' +
        x.kind +
        (resourceReason(game, x) ? " · " + resourceReason(game, x) : "") +
        '</span></div><button class="saved-toggle" aria-pressed="' +
        game.saved.has(x.id) +
        '" data-act="save" data-key="' +
        x.id +
        '">' +
        icon(game.saved.has(x.id) ? "check" : "bookmark") +
        (game.saved.has(x.id) ? "已记下" : "想试试") +
        "</button></li>",
    )
    .join("");
  const saved = resources.filter((x) => game.saved.has(x.id));
  return (
    '<div class="page-head"><h1>资源收藏与试玩</h1><p>给「' +
    escape(game.name) +
    '」挑点新东西</p></div><div class="resources"><ul class="list">' +
    list +
    "</ul>" +
    '<aside class="basket"><h2>想试试 · ' +
    saved.length +
    '</h2><p class="panel-copy">记在「' +
    escape(game.name) +
    "」的清单里。</p>" +
    (saved.length
      ? "<ul>" +
        saved
          .map(
            (x) =>
              "<li>" +
              x.name +
              (resourceReason(game, x) ? " · " + resourceReason(game, x) : "") +
              "</li>",
          )
          .join("") +
        "</ul>" +
        (saved.every((x) => resourceReason(game, x))
          ? '<p class="meta">这些项目还缺安装条件，可先留在清单里。</p>'
          : actionButton("trial", "开一份试玩副本", "primary"))
      : '<p class="empty">看到喜欢的资源，点「想试试」。</p>') +
    "</aside></div>"
  );
}
function records(game, namedRun) {
  const attempt = namedRun ? getRun(game, namedRun) : game.runs[0];
  if (namedRun && !attempt)
    return (
      '<div class="page-head"><h1>找不到这次启动</h1></div><p class="panel-copy">' +
      escape(game.name) +
      " 的记录里没有这一条。</p>" +
      actionButton("all-records", "查看这份游戏的记录", "primary")
    );
  if (!attempt)
    return (
      '<div class="page-head"><h1>' +
      escape(game.name) +
      ' 的启动记录</h1></div><div class="result"><h2>这份游戏还没启动过</h2><p class="panel-copy">第一次点启动后，可以在这里找回那一次的结果。</p>' +
      actionButton("back-home", "回到我的游戏", "primary") +
      "</div>"
    );
  const [title, desc] = copyFor(game, attempt),
    facts = factText(game, attempt);
  const routine = attempt.state === "running" || attempt.state === "finished";
  const sampleLog = {
    early: "[launcher] ProcessExitedBeforeWindow\nexit_code: 1",
    slow: "[client] Preparing client resources",
    running: "[launcher] GameWindowVisible",
    finished: "[launcher] GameProcessExited\nexit_code: 0",
  };
  const pid = Object.hasOwn(sampleLog, attempt.state);
  return (
    '<div class="page-head"><h1>启动记录</h1></div><div class="record-grid"><aside class="record-index"><h2>选择一次启动</h2><ul class="list">' +
    game.runs.map((x) => rowFor(x, x.id === attempt.id)).join("") +
    "</ul></aside>" +
    '<section class="result" aria-label="所选启动"><div class="result-header"><div class="record-game"><img src="' +
    asset +
    'covers/Grass.png" alt=""><div><strong>' +
    escape(game.name) +
    "</strong><small>" +
    escape(attempt.time) +
    "</small></div></div><span>Minecraft " +
    escape(game.version) +
    "</span></div><h2>" +
    escape(title) +
    "</h2>" +
    (routine
      ? ""
      : '<p class="panel-copy">' +
        escape(desc) +
        '</p><div class="actions">' +
        actions(game, attempt) +
        "</div>" +
        '<details id="facts"><summary>查看这次的依据</summary><dl><dt>最近到达的阶段</dt><dd>' +
        escape(facts[0]) +
        "</dd><dt>启动器收到的结果</dt><dd>" +
        escape(facts[1]) +
        "</dd><dt>关于这次游戏</dt><dd>" +
        escape(facts[2]) +
        "</dd></dl></details>") +
    '<details id="technical"><summary>技术细节与日志</summary><dl><dt>启动记录编号</dt><dd>' +
    escape(attempt.id) +
    "</dd><dt>游戏进程</dt><dd>" +
    (pid ? "已创建" : "尚未创建") +
    "</dd><dt>实际 Java</dt><dd>" +
    escape(attempt.java ?? "未记录") +
    "</dd></dl>" +
    (pid
      ? '<pre tabindex="0">' + escape(sampleLog[attempt.state]) + "</pre>"
      : '<p class="panel-copy">本次没有游戏进程日志。</p>') +
    (game.runs.length > 1
      ? actionButton("compare", "比较两次记录", "text-action", attempt.id)
      : "") +
    "</details>" +
    (interruptedStates.includes(attempt.state)
      ? actionButton("help", "预览求助摘要", "text-action", attempt.id)
      : "") +
    "</section></div>"
  );
}
function paint(focusPage = false) {
  paintedHash = location.hash;
  const { view, page, id, run } = route();
  const wasReference = !reference.hidden;
  const inReference = view === "client";
  reference.hidden = !inReference;
  show.hidden = inReference;
  document.querySelector("#scene-toolbar").hidden = inReference;
  document.querySelector(".sim").hidden = inReference;
  if (inReference) {
    renderReference(page, id, run);
    if (focusPage && !wasReference)
      referenceNav.querySelector('[aria-current="page"]').focus();
    return;
  }
  scenePicker.value = view;
  const back = document.querySelector("#back-reference");
  back.href = referenceHash(page.id, id, run);
  back.textContent = "返回「" + page.title + "」现有界面";
  const game = getGame(id);
  const previous = document.activeElement?.closest("[data-act]");
  const prevAction = previous?.dataset.act,
    prevKey = previous?.dataset.key;
  const keepDetails = new Set(
    [...show.querySelectorAll("details[open]")].map((el) => el.id),
  );
  const oldKey = show.dataset.record;
  gamePicker.innerHTML =
    (game ? "" : '<option value="">请选择游戏</option>') +
    games
      .map(
        (x) => '<option value="' + x.id + '">' + escape(x.name) + "</option>",
      )
      .join("");
  gamePicker.value = game ? id : "";
  const selected = game && (run ? getRun(game, run) : game.runs[0]);
  const key =
    view === "records" && game && selected ? game.id + "/" + selected.id : "";
  show.dataset.record = key;
  if (!game)
    show.innerHTML =
      '<div class="page-head"><h1>找不到这份游戏</h1></div><p class="panel-copy">它可能已经移走。请从“当前游戏”重新选择一份。</p>';
  else
    show.innerHTML =
      view === "home"
        ? home(game)
        : view === "discover"
          ? discover(game)
          : records(game, run);
  if (key && key === oldKey)
    for (const detail of show.querySelectorAll("details"))
      detail.open = keepDetails.has(detail.id);
  const active = game?.runs.find((x) => waitingStates.includes(x.state));
  advance.hidden = !active;
  advance.textContent =
    {
      installing: "模拟下载完成",
      slow: "模拟窗口出现",
      running: "模拟游戏退出",
    }[active?.state] ?? "";
  if (focusPage) show.focus({ preventScroll: true });
  else if (previous && !previous.isConnected) {
    const found = [...show.querySelectorAll("[data-act]")].find(
      (el) => el.dataset.act === prevAction && el.dataset.key === prevKey,
    );
    (found ?? show).focus({ preventScroll: true });
  }
}
function newRun(game) {
  if (game.runs.some((attempt) => waitingStates.includes(attempt.state)))
    return;
  const state = {
    normal: "running",
    missing: "missing",
    slow: "slow",
    early: "early",
    disk: "disk",
  }[scenario.value];
  const mins = 20 * 60 + 41 + serial++;
  const attempt = {
    id: game.id + "-run-" + serial,
    time:
      "今天 " +
      String(Math.floor(mins / 60) % 24).padStart(2, "0") +
      ":" +
      String(mins % 60).padStart(2, "0"),
    state,
    java: ["missing", "disk"].includes(state) ? null : requiredJava(game),
    materials: [...game.materials],
  };
  game.runs.unshift(attempt);
  homeRun.set(game.id, attempt.id);
  if (route().view === "records") navigate("records", game.id, attempt.id);
  else paint();
  say(game.name + "，" + copyFor(game, attempt)[0]);
}
function popup(title, body) {
  modalReturn = document.activeElement;
  sheetBody.innerHTML =
    '<h2 id="sheet-title">' + escape(title) + "</h2>" + body;
  if (!sheet.open) sheet.showModal();
}
function closeSheet() {
  sheet.close();
  if (modalReturn?.isConnected) modalReturn.focus();
}
function help(game, attempt) {
  const f = factText(game, attempt);
  const content = [
    game.name + " · " + attempt.time,
    "Minecraft " + game.version,
    copyFor(game, attempt)[0],
    ...f,
    "启动记录 " + attempt.id,
  ].join("\n");
  popup(
    "准备发给朋友的摘要",
    '<p>先看一眼，可以删掉不想分享的内容。</p><label class="dialog-field">摘要<textarea id="summary" class="report-text" rows="7">' +
      escape(content) +
      '</textarea></label><p class="meta" id="copy-status" role="status"></p><div class="actions">' +
      actionButton("copy", "复制摘要", "primary") +
      actionButton("close", "关闭") +
      "</div>",
  );
}
function compare(game, attempt) {
  const choices = game.runs.filter((other) => other.id !== attempt.id);
  if (!choices.length) return;
  popup(
    "比较两次记录",
    "<p>" +
      escape(game.name) +
      " · " +
      escape(attempt.time) +
      "</p>" +
      '<label class="dialog-field">另一条记录<select id="compare-with"><option value="">选择同一游戏的一次启动</option>' +
      choices
        .map(
          (other) =>
            '<option value="' +
            escape(other.id) +
            '">' +
            escape(other.time) +
            " · " +
            escape(names[other.state]) +
            "</option>",
        )
        .join("") +
      '</select></label><div id="compare-result" aria-live="polite"></div><div class="actions">' +
      actionButton("close", "回到这次记录", "secondary") +
      "</div>",
  );
  const picker = sheetBody.querySelector("#compare-with");
  const result = sheetBody.querySelector("#compare-result");
  picker.addEventListener("change", () => {
    const other = choices.find((candidate) => candidate.id === picker.value);
    if (!other) {
      result.replaceChildren();
      return;
    }
    const java = (run) => (run.java ? "Java " + run.java : "未记录");
    const exclusive = (run, reference) => {
      const referenceNames = new Set(reference.materials);
      return (
        run.materials.filter((name) => !referenceNames.has(name)).join("、") ||
        "无"
      );
    };
    const rows = [
      ["运行环境", java(attempt), java(other)],
      ["启动结果", names[attempt.state], names[other.state]],
      ["这次独有的资源", exclusive(attempt, other), exclusive(other, attempt)],
    ];
    result.innerHTML =
      '<table class="compare"><thead><tr><th scope="col">项目</th><th scope="col">' +
      escape(attempt.time) +
      '</th><th scope="col">' +
      escape(other.time) +
      "</th></tr></thead><tbody>" +
      rows
        .map(
          ([label, left, right]) =>
            '<tr><th scope="row">' +
            label +
            "</th><td>" +
            escape(left) +
            "</td><td>" +
            escape(right) +
            "</td></tr>",
        )
        .join("") +
      "</tbody></table>";
  });
}
function trial(game) {
  const saved = resources.filter((x) => game.saved.has(x.id));
  const allowed = saved.filter((x) => !resourceReason(game, x));
  const held = saved.filter((x) => resourceReason(game, x));
  if (!allowed.length) return;
  popup(
    "开一份试玩副本",
    "<p>用独立的游戏目录尝试下面的资源。原来的「" +
      escape(game.name) +
      "」仍可单独打开。</p><ul>" +
      allowed.map((x) => "<li>" + x.name + "</li>").join("") +
      "</ul>" +
      (held.length
        ? "<p>留在清单等待确认：" +
          held.map((x) => x.name).join("、") +
          "。</p>"
        : "") +
      '<p class="meta">使用一份新的存档目录。你的原存档保留在原游戏里。</p><div class="actions">' +
      actionButton("create-trial", "创建试玩副本", "primary", game.id) +
      actionButton("close", "再想想") +
      "</div>",
  );
}
document.addEventListener("click", async (event) => {
  const node = event.target.closest("button");
  if (!node || node.disabled) return;
  const { id } = route(),
    game = getGame(id),
    key = node.dataset.key;
  const attempt = getRun(game, key);
  switch (node.dataset.act) {
    case "close":
      closeSheet();
      break;
    case "launch":
      if (game) newRun(game);
      break;
    case "record":
      if (attempt) navigate("records", id, attempt.id);
      break;
    case "all-records":
      navigate("records", id);
      break;
    case "back-home":
      navigate("home", id);
      break;
    case "browse":
      navigate("discover", id);
      break;
    case "original":
      if (game?.trialOf) navigate("home", game.trialOf);
      break;
    case "save":
      if (!game || !resources.some((x) => x.id === key)) return;
      if (game.saved.has(key)) game.saved.delete(key);
      else game.saved.add(key);
      paint();
      say("「" + game.name + "」的想试清单现在有 " + game.saved.size + " 项。");
      break;
    case "fix-java":
      if (
        attempt?.state !== "missing" ||
        game.runs.some((x) => waitingStates.includes(x.state))
      )
        return;
      if (game.runs[0] !== attempt) {
        say("请从最近一次启动继续。");
        return;
      }
      attempt.state = "installing";
      homeRun.set(game.id, attempt.id);
      paint();
      say("正在为" + game.name + "准备 Java。");
      break;
    case "help":
      if (attempt) help(game, attempt);
      break;
    case "compare":
      if (attempt) compare(game, attempt);
      break;
    case "note":
      popup(
        "留给下次的自己",
        '<label class="dialog-field">下次想做什么？<textarea id="note" rows="3" maxlength="72">' +
          escape(game.note) +
          '</textarea></label><div class="actions">' +
          actionButton("write-note", "保存便签", "primary") +
          actionButton("close", "取消") +
          "</div>",
      );
      document.querySelector("#note").focus();
      break;
    case "write-note":
      game.note = document.querySelector("#note").value.trim();
      closeSheet();
      paint();
      say("便签已更新。");
      break;
    case "trial":
      if (game) trial(game);
      break;
    case "create-trial": {
      if (!sheet.open || !game || game.id !== key || !game.saved.size) return;
      const picks = resources
        .filter((x) => game.saved.has(x.id) && !resourceReason(game, x))
        .map((x) => x.name);
      if (!picks.length) return;
      const n = games.filter((x) => x.trialOf === id).length + 1;
      const child = {
        id: id + "-trial-" + n,
        name: game.name + " · 试玩 " + n,
        trialOf: id,
        version: game.version,
        note: "试试" + picks.join("、") + "。",
        saved: new Set(),
        materials: [...new Set([...game.materials, ...picks])],
        runs: [],
      };
      games.push(child);
      closeSheet();
      navigate("home", child.id);
      say("已打开试玩副本。");
      break;
    }
    case "copy": {
      const text = document.querySelector("#summary");
      const status = document.querySelector("#copy-status");
      try {
        await navigator.clipboard.writeText(text.value);
        if (sheet.open && status.isConnected)
          status.textContent = "摘要已复制。";
      } catch {
        if (sheet.open && text.isConnected) {
          text.focus();
          text.select();
          status.textContent = "文本已选中，请按 Ctrl+C 复制。";
        }
      }
      break;
    }
  }
});
scenePicker.addEventListener("change", () =>
  navigate(scenePicker.value, route().id),
);
gamePicker.addEventListener("change", () =>
  navigate(route().view, gamePicker.value),
);
advance.addEventListener("click", () => {
  const game = getGame(route().id),
    attempt = game?.runs.find((x) => waitingStates.includes(x.state));
  if (!attempt) return;
  attempt.state = { installing: "slow", slow: "running", running: "finished" }[
    attempt.state
  ];
  if (attempt.state !== "installing") attempt.java = requiredJava(game);
  if (attempt.state === "finished") homeRun.delete(game.id);
  paint();
  say(game.name + "，" + copyFor(game, attempt)[0]);
});
window.addEventListener("hashchange", () => {
  if (paintedHash === location.hash) return;
  if (sheet.open) sheet.close();
  paint(true);
});
paint();
