const when = (time) =>
  time ? new Date(time * 1000).toLocaleString() : "尚无记录";
const materialNames = {
  world: "世界和玩家数据",
  core: "核心和加载器",
  plugin: "插件和模组",
  config: "配置",
  pluginData: "插件自有数据",
  other: "其他文件",
};
const externalStates = {
  held: "已留存文件",
  source: "只有来源",
  missing: "还缺文件",
  unknown: "尚未核对",
};
let openedTarget;

function fold(parent, title) {
  const box = el("details", null, "duty-fold");
  box.append(el("summary", title));
  parent.append(box);
  return box;
}
function taskButton(label, work, primary = false, help) {
  const b = buttonElement(label, primary, help);
  b.onclick = async () => {
    if (b.disabled || !b.isConnected) return;
    b.disabled = true;
    try {
      await work();
    } catch (e) {
      if (b.isConnected) note(e.message || String(e));
    } finally {
      b.disabled = false;
    }
  };
  return b;
}
function inputText(parent, title, initial = "") {
  const label = el("label", title, "field"),
    input = el("input");
  input.value = initial;
  label.append(input);
  parent.append(label);
  return input;
}
function serverCaption() {
  return servers.find((s) => s.id === server)?.name || "";
}
function addTodoAction(parent, target) {
  const id = server,
    details = inlineAction(parent, "添加交班待办","把这项文件或记录和下一步说明留给下一位管理员，只做备注，不改变服务器。");
  const title = inputText(details, "接下来要做什么");
  let binding;
  details.addEventListener("action-open", () => {
    binding = !details.hidden
      ? rpc("linkedTarget", { id, target }).then(
          (link) => ({ link }),
          (e) => ({ error: e }),
        )
      : null;
  });
  details.append(
    taskButton("留下待办", async () => {
      const checked = await (binding ??
        rpc("linkedTarget", { id, target }).then((link) => ({ link })));
      if (checked.error) throw checked.error;
      if (checked.link.state !== "current")
        throw Error("对象已改变，请重新打开。");
      await rpc("saveTodo", {
        id,
        requestId: intent(),
        target: checked.link,
        title: title.value,
      });
      if (details.isConnected) {
        if (!details.hidden) details.previousElementSibling.click();
        title.value = "";
        note("已记入这台服的交班待办");
      }
    }),
  );
}
async function openDutyTarget(task, origin) {
  const link = await rpc("linkedTarget", {
    id: task.serverId,
    target: task.target,
  });
  if (!origin.isConnected || server !== task.serverId) return;
  if (link.state !== "current") {
    const prior = task.target.version || task.target.id;
    note(
      link.state === "missing"
        ? "原对象已移除，交班记录仍在。"
        : "对象已换版。原记录 " + prior + "，当前 " + (link.version || "未知"),
    );
    if (
      link.state === "changed" &&
      !origin.querySelector("[data-current-target]")
    ) {
      const current = taskButton("查看当前版本", () =>
        openDutyTarget(
          {
            ...task,
            target: {
              ...task.target,
              id: link.kind === "draft" ? link.version : link.id,
              version: link.version,
            },
          },
          origin,
        ),
      );
      current.dataset.currentTarget = "true";
      origin.append(current);
    }
    return;
  }
  openedTarget = { server, ...link };
  await show(
    {
      backup: "backups",
      draft: "maintenance",
      plugin: "plugins",
      maintenance: "history",
      server: "overview",
    }[link.kind],
  );
}
async function drawTodos(parent) {
  const id = server,
    list = el("div");
  parent.append(list);
  let offset = 0;
  const more = taskButton("再看一页", load);
  parent.append(more);
  more.hidden = true;
  async function load() {
    const page = await rpc("notebook", { id, section: "todos", offset });
    if (!parent.isConnected) return;
    if (!page.total) list.append(el("p", "这里可以留下下次值班要接着做的事。"));
    for (const todo of page.items) {
      const item = entry(
        list,
        todo.title,
        todo.completedAt
          ? "已完成 · " + todo.result
          : "待处理 · " + when(todo.createdAt),
      );
      item.append(taskButton(({backup:"查看这份备份",maintenance:"查看这次维护",draft:"查看这份草稿",plugin:"查看这个插件",server:"打开控制面板"})[todo.target.kind], () => openDutyTarget(todo, item)));
      if (!todo.completedAt) {
        const done = inlineAction(item, "记下结果"),
          result = inputText(done, "具体做完了什么");
        done.append(
          taskButton("完成这件事", async () => {
            await rpc("saveTodo", {
              id,
              requestId: intent(),
              recordId: todo.id,
              revision: todo.revision,
              result: result.value,
            });
            if (item.isConnected) await show("history");
          }),
        );
      }
    }
    offset = page.next;
    more.hidden = offset == null;
  }
  await load();
}
const stepName = {
  validated: "草稿与启动设置已核对",
  notified: "已发送停服通知",
  stopped: "已确认停服",
  backup: "维护前备份已完成",
  onDisk: "已写入磁盘",
  launched: "已发起 JVM 启动",
  ready: "本次服务端已报告就绪",
};
async function drawMaintenanceRecord(parent, recordId) {
  const r = await rpc("maintenanceRecord", { recordId });
  if (!parent.isConnected || !r) return false;
  const box=inlineAction(parent,"查看上次维护结果 · "+when(r.startedAt),"逐步查看哪些文件已写入、服务器是否重新就绪，不会再次执行维护。");
  if (recordId || r.state !== "complete") box.previousElementSibling.click();
  box.append(
    el(
      "p",
      {
        complete: "这次启动已收到就绪回执。玩法效果可进服核对。",
        failed: "维护未完成。" + r.error,
        unconfirmed: "还没有最终回执。重开后先核对下面已完成的步骤。",
      }[r.state],
    ),
  );
  const list = el("ol", null, "duty-steps");
  box.append(list);
  for (const s of r.steps)
    list.append(
      el(
        "li",
        stepName[s.step] +
          (s.detail ? " · " + s.detail : "") +
          "　" +
          when(s.time),
      ),
    );
  const changed = r.plan.changes.filter(
    (c) => !r.steps.some((s) => s.step === "onDisk" && s.detail === c.target),
  );
  if (changed.length)
    box.append(
      el("p", "尚无写盘回执　" + changed.map((c) => c.target).join("、")),
    );
  addTodoAction(box, { kind: "maintenance", id: r.id });
  if(recordId){box.tabIndex=-1;box.focus({preventScroll:true});box.scrollIntoView({block:"nearest"});}
  return true;
}
function maintenancePreview(parent, getInput) {
  const id = server,
    result = el("div", null, "duty-review");
  parent.append(result);
  return taskButton("预览本次维护", async () => {
    const input = getInput(),
      preview = await rpc("previewMaintenance", { id, ...input });
    if (!result.isConnected) return;
    result.replaceChildren(
      el("h3", serverCaption() + " · 本次维护"),
      el("p", "确认执行后：在线服先正常停服，再做整服备份、写入下面的改动并启动。原本已停服也会在完成后启动。预览本身不会改文件。"),
      el(
        "p",
        "核心 " +
          preview.jar +
          " · JVM 内存上限 " +
          (preview.heap || "由 Java 决定"),
      ),
    );
    const items = el("ul");
    for (const change of preview.changes) items.append(el("li", change.target));
    result.append(items);
    result.append(
      taskButton(
        preview.observedRun?.stopped === true ? "应用并启动服务器" : preview.observedRun?.stopped === false ? "停服维护并重启" : "应用改动并启动",
        async () => {
          if (JSON.stringify(input) !== JSON.stringify(getInput()))
            throw Error("条件已改变，请重新预览。");
          const requestId = intent();
          let failure;
          try {
            await rpc("maintain", {
              id,
              ...input,
              settingsToken: preview.settingsToken,
              observedRun: preview.observedRun,
              requestId,
            });
          } catch (e) {
            failure = e.message;
          }
          if (result.isConnected) {
            openedTarget = { server: id, kind: "maintenance", id: requestId };
            await show("maintenance");
            if (failure && server === id && page === "maintenance") note(failure);
          }
        },
        true,
      ),
    );
  });
}
async function renderPermissions(view) {
  const id = server,
    panel = group(view, "查权限依据");
  const player = field(panel, "玩家名或 UUID", "permissionPlayer"),
    world = field(panel, "世界名", "permissionWorld"),
    permission = field(panel, "权限项", "permissionNode");
  panel.querySelector("h2").after(el("p","想知道某位玩家在这个世界能不能使用某项权限？这里读取权限系统的回答，不授予权限，也不会执行玩家命令。"));
  world.placeholder = "例如 world_nether";
  permission.placeholder = "例如 essentials.home";
  const setup = inlineAction(panel, "准备只读查询插件");
  const check = async () => {
    setup.replaceChildren(el("p","核对核心、插件和维护草稿…"));
    try {
      const info = await rpc("permissionSetup", {id});
      if (!view.isConnected || server !== id) return;
      setup.replaceChildren(el("p", info.reason));
      if (info.canStage) {
        setup.append(el("p",info.dependency), taskButton("加入插件草稿",async () => {
          if (!view.isConnected || server !== id) return;
          await rpc("stagePermissionBridge",{id,review:info});
          if (setup.isConnected && server === id) await show("maintenance");
        }));
      }
    } catch(e) {
      setup.replaceChildren(el("p",e.message));
    }
    if (setup.isConnected) setup.append(taskButton("重新核对",check));
  };
  setup.addEventListener("action-open", () => { if (!setup.hidden) void check() });
  const output = el("div", null, "duty-review");
  output.setAttribute("role", "status");
  const explain = {
    not_running: "先启动这台服，并等控制面板显示已就绪。",
    missing_plugin: "目录中未找到 LuckPerms。",
    missing_bridge: "需要给这台服安装随套件签名的只读查询插件，再启动一次。",
    timeout: "本次运行没有在时限内回答。请核对插件是否已启用。",
    world_unavailable: "这次运行未载入该世界。",
    identity_unknown: "LuckPerms 无法对应这个玩家。可以改用已核对的 UUID。",
    query_failed: "插件读取用户数据失败。",
  };
  let version = 0;
  [player, world, permission].forEach((input) =>
    input.addEventListener("input", () => {
      version++;
      output.replaceChildren();
    }),
  );
  row(
    panel,
    taskButton(
      "查询这项权限",
      async () => {
        const turn = ++version;
        output.replaceChildren(el("p", "等待这台服务器上的权限插件回答…"));
        const r = await rpc("permissions", {
          id,
          player: player.value.trim(),
          world: world.value.trim(),
          permission: permission.value.trim(),
        });
        if (!output.isConnected || turn !== version) return;
        const decision =
          (!r.reason &&
            typeof r.decision === "string" &&
            { true: "允许", false: "明确拒绝", undefined: "未定义" }[
              r.decision
            ]) ||
          "未知";
        output.replaceChildren(
          el("h3", decision + " · " + r.permission),
          el(
            "p",
            serverCaption() +
              "　" +
              r.player +
              " · " +
              r.world +
              "　" +
              when(r.observedAt),
          ),
        );
        if (r.reason) {
          output.append(el("p", explain[r.reason] || "证据不足"));
          if (r.reason === "missing_bridge")
            output.append(el("p","请先在「准备只读查询插件」里核对插件和依赖。"));
          return;
        }
        output.append(
          el(
            "p",
            {
              current: "查询时玩家就在这个世界。",
              other_world: "按所选世界及服务器固定条件试算。",
              offline_world: "离线上下文试算，仅使用所选世界及服务器固定条件。",
            }[r.mode],
          ),
          el(
            "p",
            r.rule
              ? "命中 " +
                  r.rule +
                  (r.holder
                    ? " · " +
                      (r.holderType === "group" ? "继承自组 " : "玩家规则 ") +
                      r.holder
                    : "")
              : "插件未提供命中的规则。",
          ),
        );
        const details = fold(output, "查看依据");
        for (const [key, val] of [
          ["玩家 UUID", r.uuid],
          [
            "身份依据",
            {
              online: "当前在线账号",
              supplied_uuid: "按所填 UUID 试算",
              stored_name: "LuckPerms 保存的名字对应关系",
            }[r.identitySource],
          ],
          ["环境采集", when(r.contextAt)],
          ["插件", "LuckPerms " + r.pluginVersion],
          ["查询适配器", r.adapter],
          ["运行编号", r.generation],
          ["世界编号", r.worldId],
          ["查询条件", JSON.stringify(r.context)],
          ["规则条件", JSON.stringify(r.ruleContext)],
        ])
          if (val) entry(details, key, val);
      },
      true,
    ),
  );
  panel.append(output);
}
async function thumb(file) {
  if (!file) return undefined;
  if (
    file.size > 12 * 1024 * 1024 ||
    !["image/png", "image/jpeg", "image/webp"].includes(file.type)
  )
    throw Error("请选择 12 MiB 以内的 PNG、JPEG 或 WebP 图片。");
  const bitmap = await createImageBitmap(file);
  try {
    const canvas = el("canvas");
    let size = 512;
    while (size >= 64) {
      const scale = Math.min(1, size / Math.max(bitmap.width, bitmap.height));
      canvas.width = Math.max(1, Math.round(bitmap.width * scale));
      canvas.height = Math.max(1, Math.round(bitmap.height * scale));
      canvas
        .getContext("2d")
        .drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      const url = canvas.toDataURL("image/jpeg", 0.75);
      if (url.length <= 44000) return url;
      size = Math.floor(size * 0.7);
    }
    throw Error("这张图无法生成书签缩略图。");
  } finally {
    bitmap.close();
  }
}
function renderBookmarks(parent, backups, selectedId) {
  const id = server,
    box = inlineAction(parent, "世界书签", "给一次事件记个名字或配张图，也可以关联已有备份。书签本身不保存世界，不能拿来回档。"),
    list = el("div");
  const title = inputText(box, "记住这一刻"),
    photo = el("input");
  photo.type = "file";
  photo.accept = "image/png,image/jpeg,image/webp";
  photo.setAttribute("aria-label", "可选截图");
  const photoLabel = el("label", "可选截图", "field");
  photoLabel.append(photo);
  box.append(photoLabel);
  const choices = [["", "先记事件"]];
  if (backups.length) choices.push(["selected", "时间轴选中的备份"]);
  function chosen(value) {
    return value === "selected" ? selectedId() : value || null;
  }
  parent.addEventListener("backupselected", (e) => {
    for (const op of box.querySelectorAll('option[value="selected"]'))
      op.textContent = "时间轴所选 · " + when(e.detail.createdAt);
  });
  const link = selectField(box, "关联备份", choices);
  box.append(
    taskButton("保存世界书签", async () => {
      const label = title.value,
        backupId = chosen(link.value),
        image = await thumb(photo.files[0]);
      await rpc("saveBookmark", {
        id,
        requestId: intent(),
        title: label,
        backupId,
        photo: image,
      });
      if (box.isConnected) {
        title.value = "";
        photo.value = "";
        await reload();
      }
    }),
    list,
  );
  let offset = 0,
    loadVersion = 0;
  async function reload(append = false) {
    const version = ++loadVersion;
    if (!append) {
      offset = 0;
      list.replaceChildren();
    }
    const page = await rpc("notebook", { id, section: "bookmarks", offset });
    if (!list.isConnected || version !== loadVersion) return;
    for (const item of page.items) {
      const snapshot = backups.find((b) => b.id === item.backupId);
      const details = fold(list, item.title);
      details.append(
        el("p", "事件　" + when(item.createdAt)),
        el(
          "p",
          snapshot
            ? "备份　" + when(snapshot.createdAt)
            : "尚未关联已完成的备份",
        ),
      );
      if (item.photo)
        details.addEventListener("toggle", async () => {
          if (!details.open || details.querySelector("img")) return;
          try {
            const src = await rpc("bookmarkPhoto", { id, recordId: item.id });
            if (src && details.isConnected && !details.querySelector("img")) {
              const image = el("img");
              image.className = "bookmark-image";
              image.src = src;
              image.alt = item.title;
              details.prepend(image);
            }
          } catch (e) {
            if (details.isConnected) note(e.message);
          }
        });
      const name = inputText(details, "书签名", item.title),
        backup = selectField(
          details,
          "关联到",
          item.backupId
            ? [
                ...choices,
                [
                  item.backupId,
                  "保留原关联 · " +
                    (snapshot ? when(snapshot.createdAt) : item.backupId),
                ],
              ]
            : choices,
        );
      backup.value = item.backupId || "";
      details.append(
        taskButton("保存书签修改", async () => {
          await rpc("saveBookmark", {
            id,
            requestId: intent(),
            recordId: item.id,
            revision: item.revision,
            title: name.value,
            backupId: chosen(backup.value),
          });
          if (details.isConnected) await reload();
        }),
      );
    }
    if (page.next != null) {
      offset = page.next;
      const more = taskButton("更多书签", async () => {
        more.remove();
        await reload(true);
      });
      list.append(more);
    }
  }
  let loaded = false;
  box.addEventListener("action-open", () => {
    if (!box.hidden && !loaded) {
      loaded = true;
      reload().catch((e) => {
        loaded = false;
        note(e.message);
      });
    }
  });
}

function renderInventory(parent, backup) {
  const id = server, box = el("section", null, "snapshot-inventory"), body = el("div");
  box.append(el("h3","备份里的文件"), body);
  parent.append(box);
  const search = inputText(box, "查找备份文件");
  search.type = "search";
  search.placeholder = "例如 server.properties";
  box.insertBefore(search.closest("label"), body);
  let generation = 0, timer, selectedCategory = "", verificationOpen = false;
  search.oninput = () => {
    generation++;
    body.textContent = "正在筛选备份文件…";
    clearTimeout(timer);
    timer=setTimeout(()=>{if(box.isConnected) readInventory();},180);
  };
  async function load(category = selectedCategory) {
    selectedCategory = category;
    const turn = ++generation, query = search.value;
    const fetchPage = (offset) =>
      rpc("backupInventory", { id, backupId: backup.id, query, category, offset });
    const r = await fetchPage(0);
    if (!body.isConnected || turn !== generation) return;
    body.replaceChildren();
    const filters = selectField(body, "文件类别", [
      ["", "全部文件"],
      ...Object.entries(materialNames).map(([key, label]) => [
        key,
        label + " · " + (r.counts[key] || 0),
      ]),
    ]);
    filters.value = category;
    filters.onchange = () => load(filters.value).catch((e) => note(e.message));
    const names = el("div", null, "snapshot-files");
    names.setAttribute("aria-label","备份文件列表");
    body.append(names);
    if (!r.total) names.append(el("p", query ? "没有匹配的备份文件。" : "这个类别没有文件。"));
    const selected = el("section", null, "selected-member");
    selected.hidden = true;
    body.append(selected);
    function choose(f, button) {
      for (const row of names.querySelectorAll("[aria-pressed]")) row.setAttribute("aria-pressed", String(row === button));
      selected.hidden=false;
      const heading=el("strong", f.path), notice=el("p","选择文件夹，保留原文件名。不改原服，不覆盖同名文件。");
      notice.setAttribute("role","status");
      const actions=el("div",null,"row"), preview=el("pre"); preview.hidden=true;
      selected.replaceChildren(heading,actions,notice,preview);
      if (/\.(properties|ya?ml|json|txt|toml|conf|cfg|log|md)$/i.test(f.path)) actions.append(taskButton("预览文本",async()=>{
        if(!preview.hidden){preview.hidden=true;preview.textContent="";return;}
        const text=await rpc("previewBackupFile",{id,backupId:backup.id,file:f.path});
        if(preview.isConnected){preview.textContent=text;preview.hidden=false;}
      }));
      actions.append(taskButton("另存一份…",async()=>{
        const dest=await rpc("pick",{kind:"folder"});
        if(!dest||!heading.isConnected)return;
        const result=await rpc("saveBackupFile",{id,backupId:backup.id,file:f.path,
          destination:dest.replace(/[\\/]+$/, "") + "/" + f.path.split(/[\\/]/).at(-1),requestId:intent()});
        if(notice.isConnected)notice.textContent="已核对并另存到 " + result.destination + "。原服未改动。";
      },true));
    }
    let page = r;
    function drawRows() {
      for (const f of page.rows) {
        const line=buttonElement("");
        line.className="member-choice";
        line.setAttribute("aria-pressed","false");
        line.append(el("span",f.path),el("small",materialNames[f.category]));
        line.onclick=()=>choose(f,line);
        names.append(line);
      }
      if (page.next != null) {
        const more = taskButton("再看 64 项", async () => {
          const next = await fetchPage(page.next);
          if (more.isConnected) {
            more.remove();
            page = next;
            drawRows();
          }
        });
        names.append(more);
      }
    }
    drawRows();
    const verification = inlineAction(body, "核对备份材料");
    if(verificationOpen) verification.previousElementSibling.click();
    verification.addEventListener("action-open",()=>verificationOpen=!verification.hidden);
    const check = r.checked;
    const countState = (key) =>
      r.external.filter((m) => m.state === key).length;
    verification.append(
      el(
        "p",
        r.external.length
          ? "外部材料　已留存 " +
              countState("held") +
              " 份，只有来源 " +
              countState("source") +
              " 份，还缺 " +
              countState("missing") +
              " 份，待核对 " +
              countState("unknown") +
              " 份。"
          : "尚未登记外部材料。如果插件另用数据库，请在下方记下导出文件。",
      ),
    );
    verification.append(
      el(
        "p",
        check
          ? when(check.observedAt) +
              " 实读 " +
              check.checkedFiles +
              " 个文件 · " +
              (check.issueCount
                ? "发现 " + check.issueCount + " 处问题"
                : "文件指纹一致")
          : "这份备份已经完成。可以重新读一遍磁盘，确认文件仍然完整。",
      ),
    );
    if (check?.issueCount) {
      const problems = el("ul");
      verification.append(problems);
      for (const item of check.issues)
        problems.append(
          el(
            "li",
            item.path +
              " · " +
              {
                missing: "缺少",
                changed: "内容改变",
                unlisted: "清单外文件",
                unreadable: "无法读取",
                external_changed: "外部材料缺失或改变",
              }[item.reason],
          ),
        );
      verification.append(
        el("p", "历史快照可能共享相同文件。请分别核对同一文件所在的其他备份。"),
      );
    }
    verification.append(
      taskButton("逐文件校验", async () => {
        await rpc("verifyBackup", { id, backupId: backup.id });
        if (body.isConnected) await load(category);
      }),
    );
    const external = inlineAction(body, "管理外部材料 · " + r.external.length + " 项");
    external.append(
      el(
        "p",
        "数据库导出和私有依赖可在这里留一份。地图与数据库的保存时间由服主核对。",
      ),
    );
    for (const m of r.external) {
      const item = entry(
        external,
        m.label,
        externalStates[m.state] +
          (m.filename ? " · " + m.filename : m.source ? " · " + m.source : ""),
      );
      if (m.state !== "held") {
        const file = field(item, "找回的文件", "replace-" + m.id, "file");
        item.append(
          taskButton("补齐这份材料", async () => {
            await rpc("saveMaterial", {
              id,
              requestId: intent(),
              backupId: backup.id,
              materialId: m.id,
              revision: m.revision,
              label: m.label,
              state: "held",
              path: file.value,
            });
            if (body.isConnected) await load(category);
          }),
        );
      }
    }
    const label = inputText(external, "材料名称"),
      state = selectField(
        external,
        "手头有什么",
        Object.entries(externalStates),
      ),
      file = field(external, "已导出的文件", "material-" + backup.id, "file"),
      source = inputText(external, "来源说明");
    function toggle() {
      file.closest("label").hidden = state.value !== "held";
      source.closest("label").hidden = state.value !== "source";
    }
    state.onchange = toggle;
    toggle();
    external.append(
      taskButton("记入这份备份", async () => {
        await rpc("saveMaterial", {
          id,
          backupId: backup.id,
          requestId: intent(),
          label: label.value,
          state: state.value,
          path: state.value === "held" ? file.value : undefined,
          source: state.value === "source" ? source.value : undefined,
        });
        if (body.isConnected) await load(category);
      }),
    );
    const exportBox = inlineAction(body, "导出可移交的副本"),
      dest = field(exportBox, "尚不存在的新目录", "export-" + backup.id);
    exportBox.append(
      el("p", "新目录将包含可写服务端、文件指纹、已留存的外部材料和恢复说明。"),
      taskButton("导出到新目录", async () => {
        const r = await rpc("exportMaterials", {
          id,
          requestId: intent(),
          backupId: backup.id,
          destination: dest.value,
        });
        if (body.isConnected) note("已导出到 " + r.destination);
      }),
    );
  }
  function readInventory() {
    body.textContent = "正在读取文件清单…";
    load().catch(e => {
      if (body.isConnected) body.replaceChildren(el("p", e.message), taskButton("重新读取文件", readInventory));
    });
  }
  readInventory();
}
function renderTrials(parent, backup) {
  const id = server,
    box = inlineAction(parent, "建立独立测试副本…", "想先验证备份能不能开服，用它准备一台独立测试服。不会启动或覆盖原服；开副本前仍要核对数据库连接。"),
    list = el("div");
  box.append(list);
  box.append(
    el(
      "p",
      "用这份备份准备一台已停止的本机测试服。开服前可先检查插件的数据库和外部连接。",
    ),
  );
  const options = inlineAction(box, "指定目录和端口"),
    dest = field(options, "副本的新目录", "trial-dest-" + backup.id),
    port = field(options, "测试服端口", "trial-port-" + backup.id);
  dest.placeholder = "留空由套件创建";
  port.placeholder = "留空分配本机端口";
  async function refresh() {
    const copies = await rpc("trialCopies", { id, backupId: backup.id });
    if (!list.isConnected) return;
    list.replaceChildren();
    for (const c of copies) {
      const state = c.run?.checkedInGame
        ? "服主已在游戏中核对"
        : c.run?.readyAt
          ? "服务端曾报告就绪"
          : c.run
            ? "曾发起启动"
            : "已准备，尚未启动";
      const item = entry(list, c.name, state + " · " + c.root);
      item.append(
        taskButton("打开这个测试副本", async () => {
          await listServers(c.id);
          await show("overview");
        }),
      );
    }
  }
  let first = true;
  box.addEventListener("action-open", () => {
    if (!box.hidden && first) {
      first = false;
      refresh().catch((e) => {
        first = true;
        note(e.message);
      });
    }
  });
  box.append(
    taskButton(
      "准备停止的副本",
      async () => {
        const input = { id, backupId: backup.id, requestId: intent() };
        if (dest.value.trim()) input.destination = dest.value.trim();
        if (port.value.trim()) input.port = Number(port.value);
        await rpc("clone", input);
        if (box.isConnected) {
          await refresh();
          note("副本已经准备好，正式服可以继续使用。");
        }
      },
      true,
    ),
  );
}
async function showLaunchEvidence(panel) {
  const r = await rpc("runEvidence");
  if (!panel.isConnected) return;
  panel.append(
    el(
      "p",
      r
        ? "上一次实际交给 Java 的内存上限　" +
            (r.heap || "由 Java 决定") +
            " · " +
            when(r.startedAt)
        : "还没有由套件启动这台服的记录。",
    ),
  );
}
