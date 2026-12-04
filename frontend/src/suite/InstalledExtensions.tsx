import { ServerEnvironment } from "./ServerEnvironment";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowDownToLine,
  FilePlus2,
  Package,
  Puzzle,
  Search,
} from "lucide-react";
import { actionHint } from "../lib/actionHints";
import {
  reason,
  type Change,
  type InstalledExtension as Item,
  type PageContext,
} from "./contract";
import { Saved } from "./catalog/DownloadShelf";
import { Feedback, useCatalogActions, useRead } from "./catalog/shared";

const changes: Record<string, string> = {
  install: "待安装或更新",
  modInstall: "待安装或更新",
  enable: "待启用",
  modEnable: "待启用",
  disable: "待停用",
  modDisable: "待停用",
};
const keyOf = (item: Item) =>
  (item.type === "mod" ? "mods/" : "") + item.file.replace(/\.disabled$/, "");
const stateOf = (item: Item) =>
  item.error
    ? "需核对"
    : item.clientOnly
      ? "仅客户端"
      : item.enabledOnDisk
        ? "未停用"
        : "已停用";
function Handoff({ ctx, file }: { ctx: PageContext; file: string }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const node = ref.current!;
    ctx.attachTodo(node, file);
    return () => node.replaceChildren();
  }, [ctx, file]);
  return <div ref={ref} />;
}
function Detail({
  item,
  dependents,
  ctx,
}: {
  item: Item;
  dependents: Item[];
  ctx: PageContext;
}) {
  return (
    <div className="extension-detail">
      <p>
        {item.error
          ? "读取声明失败：" + item.error
          : item.description || "作者没有在这个文件中提供介绍。"}
      </p>
      <dl>
        <dt>实际文件</dt>
        <dd>
          {item.type === "mod" ? "mods/" : "plugins/"}
          {item.file}
        </dd>
        {!!item.authors?.length && (
          <>
            <dt>作者</dt>
            <dd>{item.authors.join("、")}</dd>
          </>
        )}
        {!!item.modIds?.length && (
          <>
            <dt>模组标识</dt>
            <dd>{item.modIds.join("、")}</dd>
          </>
        )}
        <dt>它需要</dt>
        <dd>
          {item.depends?.length
            ? item.depends.join("、")
            : "清单未列出必需前置"}
        </dd>
        <dt>哪些扩展需要它</dt>
        <dd>
          {dependents.length
            ? dependents.map((d) => d.name).join("、")
            : "在已扫描的文件中未发现声明"}
        </dd>
        {!!item.commands?.length && (
          <>
            <dt>声明的命令</dt>
            <dd>{item.commands.map((c) => "/" + c).join("、")}</dd>
          </>
        )}
      </dl>
      {item.type === "plugin" && !item.error && (
        <Handoff ctx={ctx} file={item.file} />
      )}
    </div>
  );
}
const filters = ["全部", "未停用", "已停用", "有计划", "需核对"] as const;
type Filter = (typeof filters)[number];
const filterHelp: Record<Filter, string> = {
  全部: "这里同时列出服内文件和待安装项。文件未停用，不代表开服时已成功加载。",
  未停用: "这些 JAR 保留原名。要确认这次开服有没有成功加载，请看启动日志。",
  已停用:
    "文件保留为 .jar.disabled，设置和数据没有删除。可以在这里计划重新启用。",
  有计划:
    "包括待安装的新文件和已有文件的启停计划。撤回只取消这一项，不删除文件。",
  需核对:
    "这里列出无法读取声明、仅限客户端或文件名冲突的扩展。展开文件可查看原因。",
};
function matches(
  item: Item,
  filter: Filter,
  collision: boolean,
  plan?: Change,
) {
  switch (filter) {
    case "全部":
      return true;
    case "未停用":
      return (
        item.enabledOnDisk && !item.error && !item.clientOnly && !collision
      );
    case "已停用":
      return !item.enabledOnDisk;
    case "有计划":
      return !!plan;
    case "需核对":
      return !!item.error || !!item.clientOnly || collision;
  }
}
export function InstalledExtensions({ ctx }: { ctx: PageContext }) {
  const [shelf, setShelf] = useState(false);
  const { notice, busy, revision, operate } = useCatalogActions();
  const load = useCallback(
    () => (shelf ? Promise.resolve(null) : ctx.rpc("extensionLibrary")),
    [ctx, shelf],
  );
  const [library] = useRead(load, revision);
  const items =
    library && "value" in library ? (library.value?.items ?? []) : [];
  const [facts] = useRead(
    useCallback(
      () => (shelf ? ctx.rpc("details") : Promise.resolve(null)),
      [ctx, shelf],
    ),
  );
  return (
    <>
      <div className="catalog-tabs" aria-label="扩展位置">
        <button aria-pressed={!shelf} onClick={() => setShelf(false)}>
          这台服务器
        </button>
        <button aria-pressed={shelf} onClick={() => setShelf(true)}>
          本机下载{items.length ? " · " + items.length : ""}
        </button>
      </div>
      {!shelf && items.length > 0 && (
        <p className="catalog-library-link">
          最近下载：<strong>{items[0].title}</strong>
          <button onClick={() => setShelf(true)}>查看下载文件</button>
        </p>
      )}
      {shelf ? (
        <>
          {notice && (
            <p role={notice.kind === "error" ? "alert" : "status"}>
              {notice.text}{" "}
              {notice.kind === "staged" && (
                <button onClick={() => setShelf(false)}>查看待安装项</button>
              )}
            </p>
          )}
          <Saved
            ctx={ctx}
            target={facts && "value" in facts ? (facts.value ?? {}) : {}}
            operate={operate}
            busy={busy}
            revision={revision}
          />
        </>
      ) : (
        <ServerFiles ctx={ctx} />
      )}
    </>
  );
}
function ServerFiles({ ctx }: { ctx: PageContext }) {
  const { rpc } = ctx;
  const [files, refreshFiles] = useRead(
    useCallback(() => rpc("extensionInventory"), [rpc]),
  );
  const [planState, refreshPlan] = useRead(
    useCallback(() => rpc("pending"), [rpc]),
  );
  const refreshAll = () => {
    refreshFiles();
    refreshPlan();
  };
  const [query, search] = useState(""),
    [filter, setFilter] = useState<Filter>("全部");
  const [selected, select] = useState(ctx.focusFile ?? ""),
    [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState(false),
    [message, say] = useState(""),
    [error, fail] = useState("");
  const [limit, setLimit] = useState(35);
  const refreshing = useRef(false);
  const lock = useRef(false),
    deepLink = useRef(ctx.focusFile);
  useEffect(() => {
    if (
      deepLink.current &&
      files &&
      "value" in files &&
      planState &&
      "value" in planState
    ) {
      const key = deepLink.current;
      const at = files.value.items.findIndex(
        (i) => (i.type === "mod" ? "mods/" : "") + i.file === key,
      );
      if (at >= limit) {
        setLimit(at + 1);
        return;
      }
      deepLink.current = undefined;
      const node = document.querySelector<HTMLButtonElement>(
        '[data-extension="' + CSS.escape(key) + '"]',
      );
      node?.focus({ preventScroll: true });
      node?.scrollIntoView({ block: "nearest" });
    }
  }, [files, planState, limit]);
  useEffect(() => {
    if (refreshing.current) {
      refreshing.current = false;
      lock.current = false;
      setBusy(false);
    }
  }, [planState]);
  async function work(action: () => Promise<string | void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    say("");
    fail("");
    try {
      const result = await action();
      if (result) say(result);
    } catch (e) {
      fail(reason(e));
    } finally {
      refreshing.current = true;
      setConfirm("");
      refreshPlan();
    }
  }
  if (!files || "error" in files)
    return (
      <Feedback
        data={files}
        retry={refreshFiles}
        waiting="正在读取服务器目录中的扩展文件…"
      />
    );
  if (!planState || "error" in planState)
    return (
      <Feedback
        data={planState}
        retry={refreshPlan}
        waiting="正在核对待执行改动…"
      />
    );
  const inventory = files.value,
    plan = planState.value;
  const rows = inventory.items;
  const canImport =
    ["Paper", "Bukkit"].includes(inventory.kind ?? "") ||
    (!!inventory.version &&
      ["Fabric", "Forge", "NeoForge"].includes(inventory.kind ?? ""));
  const copies = new Map<string, number>();
  for (const item of rows) {
    const key = keyOf(item).toLowerCase();
    copies.set(key, (copies.get(key) ?? 0) + 1);
  }
  const pending = new Map(plan.changes.map((c) => [c.target.toLowerCase(), c]));
  const pendingFor = (i: Item) => pending.get(keyOf(i).toLowerCase());
  const ids = (i: Item) => (i.type === "plugin" ? [i.name] : (i.modIds ?? []));
  const dependentOn = (i: Item) =>
    rows.filter(
      (other) =>
        other !== i &&
        other.type === i.type &&
        other.enabledOnDisk &&
        (other.depends ?? []).some((dep) =>
          ids(i).some((k) => k.toLowerCase() === dep.toLowerCase()),
        ),
    );
  const affectedByStop = (i: Item) =>
    dependentOn(i).filter(
      (other) =>
        !["disable", "modDisable"].includes(pendingFor(other)?.kind ?? ""),
    );
  const q = query.trim().toLowerCase();
  const visible = rows.filter(
    (item) =>
      matches(
        item,
        filter,
        (copies.get(keyOf(item).toLowerCase()) ?? 0) > 1,
        pendingFor(item),
      ) &&
      (q.startsWith("/")
        ? item.commands?.some((c) => c.toLowerCase().includes(q.slice(1)))
        : [item.name, item.file, item.description, ...(item.modIds ?? [])].some(
            (s) => s?.toLowerCase().includes(q),
          )),
  );
  const present = new Set(rows.map((i) => keyOf(i).toLowerCase()));
  const newFiles = plan.changes.filter(
    (c) =>
      ["install", "modInstall"].includes(c.kind) &&
      !present.has(c.target.toLowerCase()),
  );
  const plannedMatches =
    filter === "全部" || filter === "有计划"
      ? newFiles.filter((c) =>
          [c.name, c.target].some((v) => v.toLowerCase().includes(q)),
        )
      : [];
  const toggle = (item: Item) =>
    void work(async () => {
      await rpc("toggleExtension", {
        target: keyOf(item),
        enable: !item.enabledOnDisk,
        revision: plan.revision,
      });
      return (
        item.name +
        (item.enabledOnDisk ? " 已计划停用" : " 已计划启用") +
        "，文件尚未改变。"
      );
    });
  return (
    <div className="extension-manager">
      <div className="extension-lead">
        <div>
          <h2>
            服务器扩展{" "}
            <small>
              目录内 {rows.length} 项
              {newFiles.length > 0
                ? " · 待安装 " + newFiles.length + " 项"
                : ""}
            </small>
          </h2>
          <p>计划启停不会立刻改服，确认执行维护后才生效。</p>
        </div>
        <div className="catalog-actions">
          <button onClick={ctx.openDownloads} className="primary">
            <ArrowDownToLine size={16} />
            去下载中心
          </button>
          {canImport ? (
            <button
              disabled={busy}
              onClick={() =>
                void work(async () => {
                  const path = await rpc("pick", { kind: "jar" });
                  if (!path || !ctx.current()) return;
                  await rpc("stageLocalExtension", { jar: path });
                  return "本地 JAR 已检查并加入待执行改动，尚未安装。";
                })
              }
              {...actionHint(
                "选择本地 JAR，读取真实描述后再加入计划，不会立即写入活动服。",
              )}
            >
              <FilePlus2 size={16} />
              导入本地 JAR…
            </button>
          ) : (
            <small className="catalog-caption">
              未识别可导入的核心 · 仍可下载
            </small>
          )}
        </div>
      </div>
      <div
        className="extension-plan-bar"
        data-empty={!plan.changes.length && !message}
      >
        <span role="status">
          {message ||
            (plan.changes.length
              ? "待执行改动 · " + plan.changes.length + " 项"
              : "没有待执行改动")}
        </span>
        <button onClick={ctx.openMaintenance}>
          {plan.changes.length ? "查看改动与预览维护" : "查看维护安排"}
        </button>
      </div>
      {error && (
        <p role="alert" className="catalog-feedback">
          {error}
        </p>
      )}
      <div className="extension-filter">
        <label className="catalog-search-term">
          <Search size={16} />
          <input
            aria-label="搜索服务器扩展"
            placeholder="搜名称、文件或 /命令"
            value={query}
            onChange={(e) => {
              search(e.target.value);
              setLimit(35);
            }}
          />
        </label>
        <button disabled={busy} onClick={refreshAll}>
          刷新清单
        </button>
      </div>
      <div className="extension-filters">
        {filters.map((f) => (
          <button
            key={f}
            aria-pressed={filter === f}
            {...(f === "全部" ? {} : actionHint(filterHelp[f]))}
            onClick={() => {
              setFilter(f);
              setLimit(35);
            }}
          >
            {f}{" "}
            <small>
              {(f === "全部" || f === "有计划" ? newFiles.length : 0) +
                rows.filter((i) =>
                  matches(
                    i,
                    f,
                    (copies.get(keyOf(i).toLowerCase()) ?? 0) > 1,
                    pendingFor(i),
                  ),
                ).length}
            </small>
          </button>
        ))}
      </div>
      <p className="catalog-caption">
        {q.startsWith("/")
          ? "这里查的是哪个插件提供这个命令，不是哪些玩家有权使用。插件运行后临时添加的命令可能查不到。"
          : filterHelp[filter]}
      </p>
      {!ctx.remote && <ServerEnvironment ctx={ctx} />}
      {plannedMatches.length > 0 && (
        <ul className="catalog-file-list" aria-label="这台服的待安装项">
          {plannedMatches.map((c) => (
            <li key={c.target}>
              <div>
                <strong>{c.name}</strong>
                <p>{c.target}</p>
                <small>待安装 · 尚未写入服务器目录</small>
              </div>
              <div className="catalog-actions">
                <button onClick={ctx.openMaintenance}>预览并执行维护</button>
                <button
                  disabled={busy}
                  onClick={() =>
                    void work(async () => {
                      await rpc("discard", {
                        target: c.target,
                        revision: plan.revision,
                      });
                      return "已撤回安装计划，下载文件仍在本机。";
                    })
                  }
                >
                  撤回安装
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
      {!visible.length && !plannedMatches.length && (
        <p className="catalog-feedback">
          {rows.length
            ? "没有匹配的文件。可切回「全部」或换个关键词。"
            : "还没有扫描到插件或模组。去下载中心找扩展，或选择已有 JAR；不会替你改动原版服。"}
          {!rows.length &&
            !!plan.changes.length &&
            " 已准备的文件请到待执行改动查看。"}
        </p>
      )}
      <ul className="extension-list">
        {visible.slice(0, limit).map((item) => {
          const key = (item.type === "mod" ? "mods/" : "") + item.file,
            collision = (copies.get(keyOf(item).toLowerCase()) ?? 0) > 1,
            change = pendingFor(item),
            opened = selected === key;
          const dependents = opened || confirm === key ? dependentOn(item) : [];
          const editable =
            !collision &&
            !item.error &&
            (item.type === "plugin" ||
              (["Fabric", "Forge", "NeoForge"].includes(inventory.kind ?? "") &&
                !!inventory.version)) &&
            (item.enabledOnDisk || !item.clientOnly);
          return (
            <li key={key}>
              <div className="extension-row">
                <button
                  className="extension-name"
                  data-extension={key}
                  aria-expanded={opened}
                  onClick={() => select(opened ? "" : key)}
                >
                  {item.type === "mod" ? (
                    <Package size={20} />
                  ) : (
                    <Puzzle size={20} />
                  )}
                  <span>
                    <strong>{item.name}</strong>{" "}
                    <small>{item.version ?? ""}</small>
                    <span>
                      {item.type === "mod" ? "模组" : "插件"} · {item.file}
                    </span>
                  </span>
                  <i className="disclosure-arrow" aria-hidden="true" />
                </button>
                <span className="extension-state">
                  {collision ? "原文件与停用副本并存" : stateOf(item)}
                  {change && <b>{changes[change.kind] ?? "有计划"}</b>}
                </span>
                {change ? (
                  <button
                    disabled={busy}
                    onClick={() =>
                      void work(async () => {
                        await rpc("discard", {
                          target: change.target,
                          revision: plan.revision,
                        });
                        return "已撤回这一项，没有改动文件。";
                      })
                    }
                  >
                    撤回此项
                  </button>
                ) : (
                  editable && (
                    <button
                      disabled={busy}
                      onClick={() => {
                        if (item.enabledOnDisk && affectedByStop(item).length) {
                          setConfirm(key);
                        } else toggle(item);
                      }}
                      {...actionHint(
                        item.enabledOnDisk
                          ? "只加入停用计划。执行维护时保留原 JAR 和配置，可再启用。"
                          : "复用保留的 JAR。执行维护前会检查文件状态，不会下载另一份。",
                      )}
                    >
                      {item.enabledOnDisk ? "计划停用" : "计划启用"}
                    </button>
                  )
                )}
              </div>
              {confirm === key && (
                <div className="extension-impact">
                  <p>
                    <strong>
                      {affectedByStop(item)
                        .map((d) => d.name)
                        .join("、")}
                    </strong>{" "}
                    需要 {item.name}。
                    {item.type === "plugin"
                      ? "如果还要用这些插件，请保留它；如果都不需要，请分别计划停用。"
                      : "停用后这些模组可能无法启动；工作台不会替你一起停用。"}
                    这一步不会停服。
                  </p>
                  <button autoFocus onClick={() => setConfirm("")}>
                    暂不更改
                  </button>{" "}
                  <button disabled={busy} onClick={() => toggle(item)}>
                    仍然计划停用
                  </button>
                </div>
              )}
              {opened && (
                <Detail ctx={ctx} item={item} dependents={dependents} />
              )}
            </li>
          );
        })}
      </ul>
      {visible.length > limit && (
        <button onClick={() => setLimit((n) => n + 35)}>
          再显示 {Math.min(35, visible.length - limit)} 项（共 {visible.length}{" "}
          项）
        </button>
      )}
    </div>
  );
}
