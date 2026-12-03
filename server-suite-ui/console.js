"use strict";
const $ = (s) => document.querySelector(s);
function applyAppearance(value) {
  const { theme, reduceMotion } = value;
  Object.assign(document.documentElement.dataset, {
    theme,
    reduceMotion,
  });
}
let serial = 0,
  epoch = 0,
  server = "",
  page = "servers",
  needsSelection = false,
  active = false,
  logTimer,
  dashboardTimer;
let servers = [];
const responses = new Map(),
  drafts = new Map();
function rememberView() {
  parent.postMessage(
    {
      channel: "ylmcl.suite",
      serial: 0,
      request: {
        op: "rememberView",
        view: { server, page, needsSelection, drafts: [...drafts] },
      },
    },
    "*",
  );
}
const pages = {
  overview: "运行概况",
  startup: "启动参数",
  config: "配置文件",
  logs: "终端",
  plugins: "模组插件",
  maintenance:"待执行改动",
  downloads: "下载中心",
  creationTasks: "建服任务",
  players: "玩家管理",
  backups: "整服备份",
  points: "世界回退点",
  panelBackups: "面板备份",
  history: "维护与交班",
  preferences: "工作台设置",
};
// Pages have one owning area. Links from evidence open the exact child, not another menu.
const areas = [
  {label:"运行", icon:"LayoutDashboard", pages:["overview","logs","history","preferences"]},
  {label:"玩家", icon:"Users", pages:["players"]},
  {label:"配置与扩展", icon:"SlidersHorizontal", pages:["config","plugins","maintenance","startup"]},
  {label:"备份", icon:"Archive", pages:["points","backups"]},
];
let returnContext;
function openFromOverview(next, context) {
  returnContext = { server, next, scroll: $("main").scrollTop, focus:document.activeElement?.textContent, ...context };
  return show(next, "Vanilla", true);
}
const createChoices = [
  ["Vanilla", "原版", "从 Minecraft 官方版本目录选择"],
  ["Paper", "Paper", "为 Bukkit 插件准备的服务端"],
  ["packs", "社区整合包", "浏览 Modrinth 和 CurseForge 的整合包"],
];
const states = {
  stopped: "已停止",
  starting: "启动中",
  running: "已就绪",
  stopping: "正在停服",
  failed: "异常退出",
};
function rpc(op, args = {}) {
  const n = ++serial;
  return new Promise((ok, fail) => {
    responses.set(n, { ok, fail });
    parent.postMessage(
      {
        channel: "ylmcl.suite",
        serial: n,
        request: { op, id: server, ...args },
      },
      "*",
    );
  });
}
window.addEventListener("message", (e) => {
  if (e.source !== parent) return;
  if (e.data?.channel === "ylmcl.dismissHint") {
    dismissSuiteHint();
    return;
  }
  if (e.data?.channel === "ylmcl.appearance") {
    applyAppearance(e.data.value);
    return;
  }
  const r = responses.get(e.data?.serial);
  if (!r) return;
  responses.delete(e.data.serial);
  if (e.data.error) r.fail(Error(e.data.error));
  else r.ok(e.data.value);
});
function el(tag, text, klass) {
  const node = document.createElement(tag);
  if (text != null) node.textContent = String(text);
  if (klass) node.className = klass;
  return node;
}
function note(text) {
  $("#notice").textContent = text || "";
}
function explainAction(control, help) {
  for (const [name, value] of Object.entries(SuiteViews.actionHint(help)))
    control.setAttribute(name, value);
}
function buttonElement(text, primary, help) {
  const b = el("button", text, primary ? "primary" : "");
  b.type = "button";
  if (help) explainAction(b, help);
  return b;
}
function button(text, fn, primary = false, help) {
  const b = buttonElement(text, primary, help);
  b.onclick = async () => {
    if (active) { note("另一项操作正在进行，请稍后再试。"); return; }
    active = true;
    b.disabled = true;
    note("");
    try {
      await fn();
    } catch (e) {
      if (b.isConnected) note(e.message || String(e));
    } finally {
      active = false;
      b.disabled = false;
    }
  };
  return b;
}
function group(parent, title) {
  const a = el("article");
  a.append(el("h2", title));
  parent.append(a);
  return a;
}
function row(parent, ...items) {
  const r = el("div", null, "row");
  r.append(...items);
  parent.append(r);
  return r;
}
function entry(parent, name, detail) {
  const item = el("div", null, "entry");
  item.append(el("strong", name), el("small", detail));
  parent.append(item);
  return item;
}
function field(parent, label, key, pick, initial = "") {
  const box = el("label", null, "field"),
    line = el("span"),
    input = el("input");
  const id = server + "|" + key;
  input.value = drafts.get(id) ?? initial;
  input.oninput = () => {
    drafts.set(id, input.value);
    rememberView();
  };
  line.append(input);
  if (pick)
    line.append(
      button("浏览", async () => {
        const path = await rpc("pick", { kind: pick });
        if (path) {
          input.value = path;
          input.dispatchEvent(new Event("input"));
        }
      }),
    );
  box.append(document.createTextNode(label), line);
  parent.append(box);
  return input;
}

function selectField(parent, label, choices) {
  const box = el("label", label, "field");
  const select = el("select");
  for (const [value, name] of choices) select.add(new Option(name, value));
  box.append(select);
  parent.append(box);
  return select;
}

// Browsing can overlap other reads. Exclusive actions still own their controls.
function catalogButton(text, browse, primary = false) {
  const b = buttonElement(text, primary);
  b.onclick = async () => {
    try {
      await browse();
    } catch (error) {
      if (b.isConnected) note(error.message);
    }
  };
  return b;
}

// Version lists last for this iframe session. Paged reads share only in-flight work.
const catalogReads = new Map();
function catalogRead(op, input) {
  const key = input ? JSON.stringify([op, input]) : op;
  if (!catalogReads.has(key)) {
    const request = rpc(op, input ? { input } : {}).then(
      (value) => {
        if (input) catalogReads.delete(key);
        return value;
      },
      (error) => {
        catalogReads.delete(key);
        throw error;
      },
    );
    catalogReads.set(key, request);
  }
  return catalogReads.get(key);
}
const pagesize = 18;
async function createPage(view, initialMode) {
  const tabs = el("div", null, "create-tabs");
  const panel = el("div");
  let mode;
  async function choose(next, retry = false) {
    if (mode === next && !retry) return;
    if (mode) SuiteViews.reserveScrollRoom(panel);
    mode = next;
    for (const tab of tabs.children) tab.setAttribute("aria-pressed", String(tab.dataset.mode === mode));
    const content = el("div");
    panel.replaceChildren(content);
    await renderCreateMode(content, mode, () => choose(next, true));
  }
  for (const [key, label, hint] of createChoices) {
    const tab = catalogButton("", () => choose(key));
    tab.dataset.mode = key;
    tab.append(el("strong", label), el("small", hint));
    tabs.append(tab);
  }
  row(view, catalogButton("返回我的服务器", () => show("servers")));
  view.append(tabs, panel);
  await choose(initialMode);
}
async function renderCreateMode(view, mode, retry) {
  if (mode === "packs") {
    await browsePacks(view);
    return;
  }
  const area = group(
    view,
    mode === "Paper" ? "选择 Paper 版本" : "选择 Minecraft 版本",
  );
  const loading = el("p", "正在加载版本…");
  area.append(loading);
  try {
    const [gameList, paperList] = await Promise.all([
      catalogRead("gameVersions"),
      mode === "Paper" ? catalogRead("paperVersions") : null,
    ]);
    if (!view.isConnected) return;
    const paperVersions = paperList && new Set(paperList);
    const versions = gameList.versions.filter(({ id, kind }) =>
      mode === "Paper"
        ? paperVersions.has(id) && kind === "release"
        : kind === "release" || kind === "snapshot",
    );
    loading.remove();
    if (!versions.length) throw Error("来源没有返回可选版本");
    const groups = [
      ["release", "正式版"],
      ["snapshot", "快照 / 测试版"],
    ].filter(([kind]) => versions.some((version) => version.kind === kind));
    const channel =
      groups.length > 1 ? selectField(area, "发行类型", groups) : null;
    const version = selectField(area, "Minecraft 版本", []);
    const pending = new Map();
    const repaint = () =>
      version.replaceChildren(
        ...versions
          .filter((v) => v.kind === (channel?.value || "release"))
          .map((v) => new Option(v.id, v.id)),
      );
    repaint();
    if (channel) channel.onchange = repaint;
    createAction(area, () => {
      if (!pending.has(version.value)) pending.set(version.value, intent());
      return {
        kind: mode,
        version: version.value,
        requestId: pending.get(version.value),
      };
    });
  } catch (error) {
    if (!view.isConnected) return;
    loading.remove();
    area.append(
      el("p", error.message),
      catalogButton("重新加载", retry),
    );
  }
}

function createAction(parent, selection) {
  const agree = el("input");
  agree.type = "checkbox";
  const label = el("label", null, "toggle");
  label.append(agree, document.createTextNode("我同意 Minecraft EULA"));
  parent.append(el("p", "在本机新目录创建，不改动已有服务器。提交后可在建服任务查看进度、暂停下载或请求停止。"));
  const actions = row(
    parent,
    label,
    button("阅读 Minecraft EULA", () => rpc("eula")),
  );
  const install = taskButton(
    "下载并创建",
    async () => {
      const input = selection();
      if (!input) return;
      note("正在提交建服任务…");
      const origin = epoch;
      agree.disabled = true;
      try {
        await rpc("creationStart", {input:{...input,acceptEula:agree.checked}});
        if (epoch === origin && parent.isConnected) await show("creationTasks");
        else note("已加入建服任务，可在下载中心查看进度。");
      } catch (e) {
        note("未能提交任务：" + (e.message || String(e)));
      } finally {
        agree.disabled = false;
      }
    },
    true,
  );
  install.disabled = true;
  agree.onchange = () => {
    install.disabled = !agree.checked;
  };
  actions.append(install,catalogButton("查看建服任务",()=>show("creationTasks")));
}

async function browsePacks(view) {
  const area = group(view, "搜索整合包");
  const filters = el("div", null, "pack-search");
  area.append(filters);
  const find = field(filters, "整合包名称", "serverPackSearch");
  find.placeholder = "例如 ATM10、Better MC";
  const source = selectField(filters, "来源", [
    ["modrinth-v2", "Modrinth"],
    ["curseforge-v1", "CurseForge"],
  ]);
  const results = el("div", null, "catalog-results");
  const detail = el("section", null, "pack-detail");
  view.append(detail, results);
  const status = el("p");
  status.setAttribute("role", "status");
  area.append(status);
  let sequence = 0;
  const search = async (query, offset = 0) => {
    const turn = ++sequence;
    if (!offset) {
      results.replaceChildren();
      detail.replaceChildren();
    }
    results.querySelector(".catalog-more")?.remove();
    const input = { ...query, page: { offset, limit: pagesize } };
    results.setAttribute("aria-busy", "true");
    status.textContent = offset
      ? "正在加载更多整合包…"
      : query.search
        ? "正在搜索整合包…"
        : "正在加载热门整合包…";
    try {
      const response = await catalogRead("packSearch", input);
      if (turn !== sequence || !view.isConnected) return;
      status.textContent =
        !response.items.length && !offset ? "没有找到匹配的整合包。" : "";
      for (const project of response.items) {
        const item = el("div", null, "catalog-row");
        const heading = el("div");
        heading.append(
          el("strong", project.localized_title || project.title),
          el("small", project.summary || ""),
        );
        item.append(
          heading,
          catalogButton("选择版本", () =>
            packReleases(detail, project, input.source),
          ),
        );
        results.append(item);
      }
      if (response.page.has_more) {
        const moreButton = catalogButton("加载更多整合包", () =>
          search(query, response.page.offset + response.page.limit),
        );
        moreButton.className = "catalog-more";
        results.append(moreButton);
      }
    } catch (error) {
      if (turn !== sequence || !view.isConnected) return;
      status.textContent = error.message;
      const retry = catalogButton("重试加载", () => search(query, offset));
      retry.className = "catalog-more";
      results.append(retry);
    } finally {
      if (turn === sequence && view.isConnected)
        results.setAttribute("aria-busy", "false");
    }
  };
  const submitQuery = () =>
    search({
      source: source.value,
      category: "modpack",
      search: find.value.trim(),
    });
  const submit = catalogButton("搜索", submitQuery, true);
  find.addEventListener("keydown", (event) => {
    if (event.key === "Enter") submit.click();
  });
  source.onchange = () => submit.click();
  filters.append(submit);
  await submitQuery();
}

async function packReleases(area, project, source) {
  area.replaceChildren();
  const panel = group(area, project.localized_title || project.title);
  const hint =
    source === "curseforge-v1"
      ? "只显示作者发布了服务端包的发行版。"
      : "按整合包清单安装服务端所需文件。";
  panel.append(el("p", hint));
  let gameVersions;
  try {
    gameVersions = (await catalogRead("gameVersions")).versions;
  } catch (error) {
    if (panel.isConnected)
      panel.append(
        el("p", error.message),
        catalogButton("重新加载", () => packReleases(area, project, source)),
      );
    return;
  }
  if (!panel.isConnected) return;
  const supported = new Set(project.game_versions || []);
  const known = gameVersions.filter((v) => supported.has(v.id));
  const choices = known.length
    ? known
    : gameVersions.filter((v) => v.kind === "release");
  const game = selectField(
    panel,
    "Minecraft 版本",
    choices.map((v) => [v.id, v.id]),
  );
  const rows = el("div");
  panel.append(rows);
  let sequence = 0;
  const list = async (offset = 0) => {
    const turn = ++sequence;
    if (!offset) rows.replaceChildren();
    rows.querySelector(".catalog-more")?.remove();
    const message = el("p", "正在加载发行版…");
    rows.append(message);
    const input = {
      source,
      project_id: project.project_id,
      game_version: game.value,
      page: { offset, limit: pagesize },
    };
    try {
      const result = await catalogRead("packReleases", input);
      if (turn !== sequence || !panel.isConnected) return;
      message.remove();
      if (!result.files.length)
        rows.append(
          el(
            "p",
            source === "curseforge-v1"
              ? "此页没有作者发布的服务端包。"
              : "此页没有匹配的整合包发行版。",
          ),
        );
      for (const file of result.files) {
        const item = entry(
          rows,
          file.version_name || file.file_name,
          (file.loaders || []).join(" / "),
        );
        if (
          file.availability === "source_restricted" ||
          file.availability === "not_adapted"
        ) {
          item.append(el("small", "来源暂不提供可安装文件"));
          continue;
        }
        const requestId = intent();
        item.append(
          catalogButton("选用此发行版", () => {
            ++sequence;
            rows.replaceChildren();
            entry(
              rows,
              file.version_name || file.file_name,
              input.game_version,
            );
            createAction(rows, () => ({
              pack: { ...input, file_id: file.file_id },
              title: project.title,
              requestId,
            }));
          }),
        );
      }
      if (result.page.has_more) {
        const more = catalogButton("加载更多发行版", () =>
          list(result.page.offset + result.page.limit),
        );
        more.className = "catalog-more";
        rows.append(more);
      }
    } catch (error) {
      if (turn === sequence && panel.isConnected) {
        const failure = el("div", null, "catalog-more");
        failure.append(
          el("p", error.message),
          catalogButton("重试加载", () => list(offset)),
        );
        message.replaceWith(failure);
      }
    }
  };
  game.onchange = () => {
    void list();
  };
  area.scrollIntoView({ block: "start" });
  await list();
}
async function listServers(select, origin) {
  const latest=await rpc("list");
  if(origin!==undefined && origin!==epoch) return false;
  if(origin!==undefined && select && !latest.some(s=>s.id===select)) return false;
  servers=latest;
  const sel = $("#server");
  sel.replaceChildren();
  sel.disabled = !servers.length;
  const wanted = select ?? server;
  if (select || wanted) needsSelection = !servers.some(s => s.id === wanted);
  const missing = needsSelection;
  if (!servers.length || missing || (!wanted && (servers.length > 1 || select === ""))) sel.append(new Option(missing ? "重新选择服务器" : servers.length ? "选择服务器" : "尚未接入", ""));
  for (const item of servers) {
    const duplicate = servers.some((s) => s !== item && s.name === item.name);
    const opt = el("option", duplicate ? item.name + " · " + item.root : item.name);
    opt.value = item.id;
    sel.append(opt);
  }
  server = missing ? "" : wanted || (select !== "" && servers.length === 1 ? servers[0].id : "");
  sel.value = server;
  return true;
}
function intent() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
}
async function mutate(op, args = {}) {
  const requestId = intent();
  const origin = epoch;
  note("正在执行…");
  const result = await rpc(op, { ...args, requestId });
  if (origin === epoch) {
    await show(page);
    note("操作已完成");
  }
  return result;
}
function libraryCard(title, description, icon, action, primary = false) {
  const card = catalogButton("", action, primary);
  card.classList.add("library-card");
  card.append(
    $("#icon-" + icon).content.cloneNode(true),
    el("strong", title),
    el("span", description),
    $("#icon-ArrowUpRight").content.cloneNode(true),
  );
  return card;
}

function toggleLibraryForm(choices, control, form) {
  const opening = form.hidden;
  for (const b of choices.querySelectorAll("[aria-controls]")) {
    const target = document.getElementById(b.getAttribute("aria-controls"));
    if (target) target.hidden = true;
    b.setAttribute("aria-expanded", "false");
  }
  form.hidden = !opening;
  control.setAttribute("aria-expanded", String(opening));
  return opening;
}

function renderServerLibrary(view) {
  const choices = el("div", null, "library-choices");
  const create = libraryCard(
    "新建服务端",
    "从原版、Paper 或社区整合包开始",
    "Plus",
    () => show("create"),
    true,
  );
  const block = $(".block").cloneNode();
  block.className = "library-block";
  create.append(block);
  const take = el("article", null, "import-directory");
  take.id = "import-directory";
  take.hidden = true;
  const load = libraryCard(
    "导入已有服务端",
    "选择本机目录，识别核心与世界",
    "FolderOpen",
    () => {
      if (toggleLibraryForm(choices,load,take)) take.querySelector("button").focus();
    },
  );
  load.setAttribute("aria-controls", take.id);
  load.setAttribute("aria-expanded", "false");
  choices.append(create, load);
  view.append(choices, take);
  renderPanelConnection(view, choices);
  view.append(catalogButton("查看建服任务", () => show("creationTasks")));
  const root = field(take, "服务器所在目录", "import", "folder");
  root.readOnly = true;
  root.placeholder = "点击浏览选择目录";
  const result = el("div");
  const identify = button(
    "识别目录",
    async () => {
      result.replaceChildren();
      const selected = root.value.trim();
      if (!selected) throw Error("请先选择服务端所在目录");
      const v = await rpc("inspect", { root: selected });
      if (!take.isConnected || take.hidden || root.value.trim() !== selected)
        return;
      const preview = entry(
        result,
        (v.kind === "Unknown" ? "核心待确认" : v.kind) + " · " + v.name,
        "世界：" +
          v.worlds.join("、") +
          "　启动脚本：" +
          v.scripts.join("、") +
          "　JAR：" +
          v.jars.join("、") + (v.managed || v.launchJar ? "" : "　可先查看资料，再指定启动入口"),
      );
      preview.append(
        button(
          "接入这个目录",
          async () => {
            const added = await rpc("register", { root: selected });
            await listServers(added.id);
            await show("overview");
          },
          true,
        ),
      );
    },
    true,
  );
  root.addEventListener("input", () => result.replaceChildren());
  row(take, identify);
  take.append(result);
  if (servers.length) {
    const fleet = el("section", null, "server-fleet");
    fleet.append(el("h2", "已接入的服务器 · " + servers.length));
    view.prepend(fleet);
    for (const s of servers) {
      const item = entry(fleet, s.name, [s.kind === "Unknown" ? "核心待确认" : s.kind, s.root.replace(/^\\\\\?\\/, "")].filter(Boolean).join(" · "));
      if (s.id === server) item.append(el("small", "上次管理"));
      item.append(button("管理", async () => {
        needsSelection = false;
        server = s.id;
        $("#server").value = server;
        await show("overview");
      }));
    }
  }
}

let releasePage;
function mountSuitePage(view, kind, stateBadge) {
  const id = server;
  releasePage = SuiteViews.mount(view, kind, {
    syncCreated: async ids => {
      if (view.isConnected && ids.some(id=>!servers.some(s=>s.id===id))) {
        // Add completed servers to the picker, never change the current target here.
        await listServers(server || "",epoch);
      }
    },
    openCreated: async target => {
      if (!view.isConnected) return;
      const turn=epoch;
      const selected=await listServers(target,turn);
      if (!view.isConnected || turn!==epoch) return;
      if (!selected) throw Error("这台服务器已不在登记清单中。");
      await show("overview");
    },
    openServers: () => { if(view.isConnected) void show("servers").catch(e=>note(e.message)); },
    openPlugins: () => { if(view.isConnected) void show("plugins").catch(e=>note(e.message)); },
    startupFocus: kind === "startup" && openedTarget?.kind === "startup" ? openedTarget.id : undefined,
    id, caption: serverCaption(), remote: !!servers.find(s=>s.id===id)?.provider, openCreation:()=>{if(view.isConnected) void show("create").catch(e=>note(e.message));}, openDownloads:()=>{if(view.isConnected) void show("downloads").catch(e=>note(e.message));}, focusFile:openedTarget?.kind==="plugin"?openedTarget.id:undefined, attachTodo:(parent,file)=>addTodoAction(parent,{kind:"plugin",id:file}), openMaintenance:()=>{if(view.isConnected) void show("maintenance").catch(e=>note(e.message));}, current: () => view.isConnected, rpc: (op, args) => rpc(op, {...args, id}),
    notify: message => { if (view.isConnected) note(message); },
    draft: key => drafts.get(id+"|"+key),
    edit: (key,value) => {
      const path = id+"|"+key;
      if (value === undefined) drafts.delete(path); else drafts.set(path,value);
      rememberView();
    },
    stateChanged: state => {
      if (stateBadge && view.isConnected) {
        stateBadge.textContent = states[state] || state;
        stateBadge.dataset.state = state;
      }
    },
  });
}
async function show(next, mode = "Vanilla", fromOverview = false) {
  if (!fromOverview || returnContext?.server !== server) returnContext = null;
  releasePage?.();
  releasePage = undefined;
  releaseList?.();
  releaseList = undefined;
  clearInterval(logTimer);
  clearTimeout(dashboardTimer);
  const turn = ++epoch;
  if(next==="servers") {await listServers(undefined,turn); if(turn!==epoch)return;}
  if(openedTarget && openedTarget.server!==server) openedTarget=undefined;
  page = next;
  note("");
  const current = servers.find((s) => s.id === server);
  if (!current && !["downloads","creationTasks","create"].includes(page)) page = "servers";
  if (Boolean(current?.provider) && !["overview","logs","config","panelBackups","servers","create","downloads","creationTasks"].includes(page)) page = "overview";
  rememberView();
  $("main").scrollTop = 0;
  document.body.dataset.page = page;
  $("h1").textContent =
    { servers: "我的服务器", create: "新建服务端" }[page] || pages[page];
  $("#page-target").textContent = current && !["servers", "create", "overview", "downloads","creationTasks"].includes(page) ? current.name : "";
  const nav = $("aside nav");
  nav.replaceChildren();
  const remote = Boolean(current?.provider);
  if (remote && page === "logs") $("h1").textContent = current.provider === "pterodactyl" ? "日志文件" : "运行输出";
  const serverAreas = remote ? [{label:"运行", icon:"LayoutDashboard", pages:["overview","logs"]},{label:"配置文件", icon:"FileCog", pages:["config"]},{label:"备份",icon:"Archive",pages:["panelBackups"]}] : areas;
  const availableAreas = [...(current ? serverAreas : []), {label:"下载中心",icon:"Download",pages:["downloads","creationTasks"]}];
  const activeArea = availableAreas.find(area => area.pages.includes(page));
  const context = $("#page-context");
  context.textContent = activeArea?.label || "服务器管理";
  context.hidden = context.textContent === $("h1").textContent;
  for (const area of availableAreas) {
    const b = taskButton("", () => show(area.pages[0]));
    b.append($("#icon-" + area.icon).content.cloneNode(true), el("span", area.label));
    b.title = area.label;
    if (remote && area.pages[0] === "config") {b.dataset.panelPage="config";b.hidden=current.canReadFile===false;}
    b.setAttribute("aria-label", area.label);
    if (area === activeArea) b.setAttribute("aria-current", "page");
    nav.append(b);
  }
  const tabs = $("#section-nav");
  tabs.replaceChildren();
  if (activeArea?.pages.length > 1) for (const key of activeArea.pages) {
    const b = taskButton(remote && key === "logs" ? (current.provider === "pterodactyl" ? "日志文件" : "运行输出") : key === "downloads" ? "资源下载" : pages[key], () => show(key));
    if (key === "points") explainAction(b, "想回到机器损坏或建筑误拆之前，用这个。地图和玩家背包一起回去，不换模组和配置；常留几份也能复用相同数据。");
    if (key === "backups") explainAction(b, "准备升级整合包或迁移服务器时用。停服后连世界、模组和配置一起留一份，外部数据库要另备。");
    if (key === page) b.setAttribute("aria-current","page");
    tabs.append(b);
  }
  tabs.hidden = !tabs.childElementCount;
  const area = $("#content");
  area.replaceChildren();
  const view = el("div");
  area.append(view);
  if (returnContext) view.append(taskButton("返回运行概况", async () => {
    const origin = returnContext;
    await show("overview");
    if (!origin || server !== origin.server || page !== "overview") return;
    $("main").scrollTop = origin.scroll;
    const source = [...$("#content").querySelectorAll("button")].find(b=>b.textContent===origin.focus);
    (source || $("main")).focus({preventScroll:true});
  }));
  if (page === "downloads" || page === "creationTasks") { mountSuitePage(view,page); return; }
  if (remote && !["servers","create"].includes(page)) {
    await renderPanelWorkspace(view, current, page);
    return;
  }
  if (page === "create") {
    await createPage(view, mode);
    return;
  }
  if (page === "servers") {
    renderServerLibrary(view);
    return;
  }
  if(page==="plugins"){mountSuitePage(view,"plugins");if(openedTarget?.kind==="plugin")openedTarget=undefined;return;}
  if (page === "startup") {
    const form = el("div");
    view.append(form);
    mountSuitePage(form, "startup");
    if (openedTarget?.kind === "startup") openedTarget = undefined;
    void showLaunchEvidence(view).catch(e=>{if(view.isConnected)note(e.message);});
    return;
  }
  if (page === "config") {
    await renderConfigEditor(view);
    return;
  }
  if (page === "history") {
    const receipt=el("div");view.append(receipt);
    const recordId=openedTarget?.kind==="maintenance"?openedTarget.id:undefined;
    await drawMaintenanceRecord(receipt,recordId);
    if(turn!==epoch)return;
    if(recordId)openedTarget=undefined;
  }
  const [status, lineage] = await Promise.all([rpc("status"), rpc("lineage")]);
  if (turn !== epoch) return;
  const summary = el("header", null, "summary");
  const identity = el("div", null, "identity");
  const state = el(
    "span",
    states[status.state] || status.state,
    "runtime-state",
  );
  state.dataset.state = status.state;
  identity.append(
    state,
    el("strong", current.name + (lineage ? "（测试副本）" : "")),
  );
  summary.append(identity);
  if (page === "overview") view.append(summary);
  else $("#page-target").replaceChildren(summary);
  let reviewed;
  if (lineage && page === "maintenance") {
    const l = el("label", null, "toggle");
    reviewed = el("input");
    reviewed.type = "checkbox";
    l.append(
      reviewed,
      document.createTextNode("已核对插件数据库、外部连接和路径与正式服隔离"),
    );
    view.append(l);
  }
  if (page === "overview") {
    await renderDashboard(
      view,
      current,
      status,
      lineage,
      summary,
      identity,
      state,
    );
  } else if (page === "logs") {
    await renderTerminal(view, turn, status);
  } else if (page === "players") {
    renderPlayers(view, status);
    await renderPermissions(view);
  } else if (page === "maintenance") {
    await renderMaintenance(view,lineage,reviewed,status);
  } else if (page === "points") {
    mountSuitePage(view, "points", state);
  } else if (page === "backups") {
    await renderBackupTimeline(view, status, lineage);
  } else if (page === "preferences") {
    const prefs = await rpc("preferences"),
      card = group(view, "概览显示");
    for (const [key, label] of [
      ["showWorlds", "世界"],
      ["showBackups", "最近备份"],
      ["showMaintenance", "下次维护"],
    ]) {
      const l = el("label", null, "toggle"),
        c = el("input");
      c.type = "checkbox";
      c.checked = prefs[key];
      c.onchange = () => {
        prefs[key] = c.checked;
      };
      l.append(c, document.createTextNode(label));
      card.append(l);
    }
    const orderNames = {
      showWorlds: "世界",
      showBackups: "最近备份",
      showMaintenance: "下次维护",
    };
    const orderBox = group(view, "模块顺序");
    function drawOrder(focusKey) {
      orderBox.querySelector(".row")?.remove();
      row(orderBox, ...prefs.order.map((key, i) => {
        const move = buttonElement(orderNames[key] + " ↑");
        move.setAttribute("aria-disabled", String(i === 0));
        if (i === 0) move.tabIndex = -1;
        move.setAttribute("aria-label", "将" + orderNames[key] + "上移");
        explainAction(move, "移到上一项的位置。保存工作台后生效。");
        move.onclick = () => {
          if (i === 0) return;
          [prefs.order[i - 1], prefs.order[i]] = [key, prefs.order[i - 1]];
          drawOrder(key);
          note(orderNames[key] + "已移到第 " + i + " 项，保存工作台后生效。");
        };
        move.dataset.orderKey = key;
        return move;
      }));
      if (focusKey) orderBox.querySelector(`[data-order-key="${focusKey}"]`)?.focus();
    }
    drawOrder();
    card.append(
      button("恢复默认显示", async () => {
        Object.assign(prefs, {
          order: Object.keys(orderNames),
          showWorlds: true,
          showBackups: true,
          showMaintenance: true,
        });
        await rpc("savePreferences", { preferences: prefs });
        await show("preferences");
      }),
    );
    const clients = await rpc("clients");
    const links = group(view, "关联本机客户端");
    for (const item of clients) {
      const l = el("label", null, "toggle"),
        c = el("input");
      c.type = "checkbox";
      c.checked = prefs.clients.includes(item.id);
      c.onchange = () => {
        prefs.clients = prefs.clients.filter((v) => v !== item.id);
        if (c.checked) prefs.clients.push(item.id);
      };
      l.append(c, document.createTextNode(item.name + " · " + item.version));
      links.append(l);
    }
    if (!clients.length)
      links.append(el("p", "玩家实例库中还没有已安装的客户端。"));
    const cmds = field(
      card,
      "快捷命令（每条用竖线分开）",
      "shortcuts",
      null,
      prefs.commands.join(" | "),
    );
    row(
      card,
      button(
        "保存工作台",
        async () => {
          prefs.commands = cmds.value
            .split("|")
            .map((v) => v.trim())
            .filter(Boolean);
          await rpc("savePreferences", { preferences: prefs });
          note("已保存到这台服务器");
        },
        true,
      ),
    );
    const detach = group(view, "解除管理");
    detach.append(
      el(
        "p",
        "移出服务器列表，保留世界、插件、备份及管理记录。可以重新接入同一目录。",
      ),
      button("从列表移出", async () => {
        await rpc("detach");
        await listServers();
        await show("servers");
      }),
    );
  } else if (page === "history") {
    const handover=group(view,"交班待办");
    addTodoAction(handover,{kind:"server",id:server});
    await drawTodos(handover);
    const a = group(view, "维护记录");
    openedTarget=undefined;
    const report = group(view, "交接与诊断"),
      dest = field(report, "交接说明的新文件路径（.txt）", "handoff");
    row(
      report,
      taskButton("预览交接说明",async()=>{
        const id=server, text=await rpc("previewHandoff",{id});
        if(!report.isConnected)return;
        report.querySelector(".handoff-preview")?.remove();
        const box=el("div",null,"handoff-preview"), label=el("label","可删减交接正文","field"), editor=el("textarea");
        editor.value=text;editor.rows=10;label.append(editor);box.append(label);report.append(box);
        box.append(taskButton("导出交接说明",async()=>{const v=await rpc("handoff",{id,destination:dest.value,text:editor.value});if(box.isConnected)note("已保存到 "+v.path);}));
      }),
      button("采样并对比上次正常运行", async () => {
        const v = await rpc("diagnose");
        report.querySelector("pre")?.remove();
        report.append(
          el(
            "pre",
            [
              "进程：" + (v.status.pid || "已停止"),
              "JVM 工作集：" +
                (v.workingSetBytes == null
                  ? "无运行中 JVM"
                  : (v.workingSetBytes / 1048576).toFixed(1) + " MiB"),
              v.hasBaseline
                ? "与上次正常运行相比新增的警告和错误"
                : "尚无正常停服记录，显示当前警告和错误",
              ...(v.attempt ? ["启动记录 "+v.attempt.generation+"："+({validating_instance:"核对实例",resolving_target:"解析核心",selecting_java:"核对 Java",preparing_logs:"准备日志",starting_process:"创建进程",process_started:"已创建受管进程"}[v.attempt.stage] || v.attempt.stage)+(v.attempt.failed?"（该次启动返回错误）":""),
                ...(v.attempt.changed?.length ? ["相对正常记录有变化："+v.attempt.changed.join("、")+"；差异不等于病因。"] : [])] : []),
              ...v.messages,
            ].join("\n"),
          ),
        );
      }),
    );
    if (!servers.find(s => s.id === server)?.provider) {
      const profiler = document.createElement("details");
      profiler.append(el("summary", "用 spark 进一步定位卡顿"));
      profiler.append(el("p", "TPS 低不等于某个插件就是病因。下面只发送状态查询，不安装插件、不启动采样或上传报告。是否可用以真实控制台回执为准。"));
      const id=server;
      profiler.append(taskButton("查询 spark 状态", async () => {
        await rpc("command", {id, line:"spark profiler info"});
        if (profiler.isConnected) note("已发送状态查询，请到控制台查看本次回执。");
      }));
      profiler.append(el("p", "确认需要采样后，可在控制台手动输入 spark profiler start；结束并仅保存本地文件用 spark profiler stop --save-to-file。"));
      report.append(profiler);
    }
    const memo = field(a, "服主备注", "memo");
    row(
      a,
      button("保存备注", async () => {
        await rpc("note", { text: memo.value });
        drafts.delete(server + "|memo");
        await show("history");
      }),
    );
    const labels = {
      note: "服主备注",
      backup: "创建备份",
      start: "启动服务端",
      stop: "保存并停服",
      maintain: "执行维护",
      restore: "提取服务端文件",
      clone:"准备试恢复副本", restoreScoped:"局部恢复", promote:"提交副本改动", saveBookmark:"保存世界书签",saveTodo:"更新交班待办",saveMaterial:"登记备份材料",exportMaterials:"导出移交副本",schedule:"定时维护",
    };
    for (const h of await rpc("history")) {
      const item=entry(
        a,
        labels[h.op] || h.op,
        [
          new Date(h.time * 1000).toLocaleString(),
          h.text || h.error || h.id || (h.success ? "完成" : ""),
        ].join(" · "),
      );
      if(h.op==="maintain" && h.requestId){const inspect=taskButton("查看这次维护",async()=>{if(await drawMaintenanceRecord(item,h.requestId))inspect.remove();else note("这次请求没有已执行的步骤，请查看当时的原因。");}); item.append(inspect);}
    }
  }
}
// Move the same native select, rather than syncing two controls or hiding a narrow one.
const narrowRail = matchMedia("(max-width: 800px)");
const serverPicker = $(".server-picker");
function placeServerPicker() {
  const hadFocus = document.activeElement === $("#server");
  if (narrowRail.matches) $(".page-heading").append(serverPicker);
  else $("aside").insertBefore(serverPicker, $("nav"));
  if (hadFocus) $("#server").focus({ preventScroll: true });
}
placeServerPicker();
narrowRail.addEventListener("change", placeServerPicker);
$("#library").onclick = () => show("servers").catch((e) => note(e.message));
$("#server").onchange = (e) => {
  needsSelection = false;
  server = e.target.value;
  show("overview").catch((e) => note(e.message));
};
(async () => {
  applyAppearance(await rpc("appearance"));
  $("#library").prepend($("#icon-Server").content.cloneNode(true));
  await rpc("hello");
  const view = await rpc("readView");
  if (view) {
    server = view.server;
    needsSelection = !!view.needsSelection;
    for (const [k, v] of view.drafts) drafts.set(k, v);
  }
  await listServers();
  if (view?.cold && server) {
    await show(servers.length === 1 ? "overview" : "servers");
    return;
  }
  if (view?.server && !server) {
    await show("servers");
    note("上次管理的服务器已移出，请重新选择。");
    return;
  }
  await show(
    ["downloads","creationTasks"].includes(view?.page) && !view.cold ? view.page : server &&
      view?.server === server &&
      (pages[view.page] || view.page === "servers")
      ? view.page
      : server
        ? "overview"
        : "servers",
  );
})().catch((e) => note(e.message));
