import { actionHint } from "../../lib/actionHints";
import { useCallback, useRef, useState } from "react";
import {
  ChevronRight,
  Layers,
  Package,
  Puzzle,
  Search,
  Server,
} from "lucide-react";
import type { ResourceProject } from "../../lib/acquisition";
import { projectTags, downloadsLabel } from "../../lib/resourcePresentation";
import { reason, type PageContext } from "../contract";
import { Releases } from "./ReleaseFiles";
import { Saved } from "./DownloadShelf";
import {
  families,
  titles,
  labels,
  automatic,
  useRead,
  Feedback,
  Art,
  Pager,
  type Family,
  type Target,
  type Filters,
  type Notice,
  type Operate,
} from "./shared";
const kindHelp = {
  plugin: "给插件服添加命令、权限或管理工具，玩家通常不必另装插件。",
  mod: "模组要与加载器匹配；有些玩法模组也需要玩家安装。",
  data: "数据包修改世界的配方、战利品或规则。这里只下载 ZIP，不替你选择世界。",
} as const;
const remembered = new Map<string, Filters>();
function Explorer({
  ctx,
  target,
  targetError,
}: {
  ctx: PageContext;
  target: Target;
  targetError?: string;
}) {
  const [tab, setTab] = useState<"browse" | "saved">("browse");
  const [filters, change] = useState<Filters>(
    () => remembered.get(ctx.id) ?? automatic(target),
  );
  const [term, typeTerm] = useState(filters.term),
    [game, typeGame] = useState(filters.game),
    [detail, select] = useState<ResourceProject>();
  const [notice, setNotice] = useState<Notice>(),
    [busy, setBusy] = useState(false),
    [revision, bump] = useState(0);
  const op = useRef(false);
  function apply(next: Filters) {
    remembered.set(ctx.id, next);
    change(next);
    select(undefined);
    setNotice(undefined);
  }
  const operate: Operate = async (work, success) => {
    if (op.current) return;
    op.current = true;
    setBusy(true);
    setNotice(undefined);
    try {
      await work();
      setNotice(success);
    } catch (e) {
      setNotice({ kind: "error", text: reason(e) });
    } finally {
      op.current = false;
      setBusy(false);
      bump((v) => v + 1);
    }
  };
  const load = useCallback(
    () =>
      tab === "browse"
        ? ctx.rpc("extensionSearch", {
            query: {
              category: filters.group === "data" ? "data_pack" : "mod",
              search: filters.term,
              loader: filters.loader,
              game_version: filters.game || undefined,
              page: { offset: filters.offset, limit: 12 },
            },
          })
        : Promise.resolve(null),
    [ctx, filters, tab],
  );
  const [data, retry] = useRead(load);
  const search = (patch: Partial<Filters> = {}) =>
    apply({
      ...filters,
      term: term.trim(),
      game: game.trim(),
      offset: 0,
      ...patch,
    });
  return (
    <div className="suite-catalog">
      <div className="catalog-context">
        <Server size={17} />
        <strong>{ctx.caption || "未选择服务器"}</strong>
        <span>
          {ctx.remote
            ? "面板服 · 仅下载到本机"
            : target.kind && target.kind !== "Unknown"
              ? [target.kind, target.version].filter(Boolean).join(" · ")
              : "可手动筛选 · 仅下载到本机"}
        </span>
      </div>
      {targetError && (
        <p role="alert">
          没有读到服务器配置：{targetError}。仍可手动查找资源。
        </p>
      )}
      <div className="catalog-tabs">
        {(["browse", "saved"] as const).map((t) => (
          <button
            key={t}
            aria-pressed={tab === t}
            onClick={() => {
              setTab(t);
              setNotice(undefined);
            }}
          >
            {t === "browse" ? "发现资源" : "已下载"}
          </button>
        ))}
      </div>
      {busy && (
        <p role="status" className="catalog-notice">
          正在处理所选文件，可以离开页面；已下载的文件会留在本机。
        </p>
      )}
      {notice && (
        <div
          role={notice.kind === "error" ? "alert" : "status"}
          className="catalog-notice"
        >
          <span>{notice.text}</span>
          {notice.kind === "staged" && (
            <button onClick={ctx.openMaintenance}>
              查看待执行改动
              <ChevronRight size={15} />
            </button>
          )}
          {notice.kind === "saved" && tab !== "saved" && (
            <button onClick={() => setTab("saved")}>
              查看已下载
              <ChevronRight size={15} />
            </button>
          )}
        </div>
      )}
      {tab === "saved" ? (
        <Saved
          ctx={ctx}
          target={target}
          operate={operate}
          busy={busy}
          revision={revision}
        />
      ) : detail ? (
        <Releases
          ctx={ctx}
          project={detail}
          filters={filters}
          target={target}
          back={() => select(undefined)}
          operate={operate}
          busy={busy}
        />
      ) : (
        <>
          <div className="catalog-kinds">
            {(Object.keys(titles) as Family[]).map((k) => {
              const Icon =
                k === "plugin" ? Puzzle : k === "mod" ? Package : Layers;
              return (
                <button
                  key={k}
                  aria-pressed={k === filters.group}
                  onClick={() => {
                    const preset = automatic(target);
                    search({
                      group: k,
                      loader:
                        preset.group === k ? preset.loader : families[k][0],
                    });
                  }}
                >
                  <Icon size={18} />
                  {titles[k]}
                </button>
              );
            })}
          </div>
          <p className="catalog-kind-help">{kindHelp[filters.group]}</p>
          <div
            className="catalog-search"
            role="search"
            onKeyDown={(e) => {
              if (
                e.key === "Enter" &&
                !e.nativeEvent.isComposing &&
                e.target instanceof HTMLInputElement
              ) {
                e.preventDefault();
                search();
              }
            }}
          >
            <label className="catalog-search-term">
              <Search size={17} />
              <input
                aria-label="搜索服主资源"
                placeholder="搜索名称或关键词"
                value={term}
                maxLength={150}
                onChange={(e) => typeTerm(e.target.value)}
              />
            </label>
            {filters.group !== "data" && (
              <select
                {...actionHint(
                  "选择开服用的平台。Paper 也会查找标注为 Spigot 或 Bukkit 的插件；不同模组加载器不能互换。",
                )}
                aria-label="加载器"
                value={filters.loader}
                onChange={(e) => search({ loader: e.target.value })}
              >
                {families[filters.group].map((v) => (
                  <option key={v} value={v}>
                    {labels[v]}
                  </option>
                ))}
              </select>
            )}
            <input
              className="catalog-game"
              {...actionHint(
                "这里填 Minecraft 的游戏版本，不是插件或加载器版本。留空可跨版本浏览。",
              )}
              aria-label="Minecraft 版本筛选"
              placeholder="全部 MC 版本"
              value={game}
              maxLength={64}
              onChange={(e) => typeGame(e.target.value)}
            />
            <button className="primary" type="button" onClick={() => search()}>
              搜索
            </button>
          </div>
          <div className="catalog-file-filter">
            <h2>
              {filters.term ? "搜索结果" : "热门" + titles[filters.group]}
            </h2>
            <small>
              Modrinth{filters.game ? " · " + filters.game : ""} ·{" "}
              {labels[filters.loader]}
            </small>
          </div>
          {!data || "error" in data ? (
            <Feedback data={data} waiting="正在读取资源目录…" retry={retry} />
          ) : !data.value?.items.length ? (
            <p className="catalog-feedback">
              当前条件没有匹配项目。可换个关键词，或清空游戏版本后搜索。
            </p>
          ) : (
            <>
              <div className="catalog-grid">
                {data.value.items.map((p) => (
                  <button
                    className="catalog-card"
                    data-project={p.project_id}
                    key={p.project_id}
                    onClick={() => {
                      select(p);
                      setNotice(undefined);
                    }}
                  >
                    <Art p={p} />
                    <span className="catalog-card-copy">
                      <strong>
                        {p.localized_title || p.title}
                        {p.localized_title && p.localized_title !== p.title && (
                          <span className="catalog-original">{p.title}</span>
                        )}
                      </strong>
                      <span className="catalog-summary">
                        {p.summary || p.title}
                      </span>
                      <small>
                        {projectTags(p.categories).slice(0, 2).join(" · ")}
                        {p.downloads !== undefined
                          ? "　↓ " + downloadsLabel(p.downloads)
                          : ""}
                      </small>
                    </span>
                    <ChevronRight size={16} />
                  </button>
                ))}
              </div>
              <Pager
                offset={filters.offset}
                limit={12}
                hasMore={!!data.value.page.has_more}
                move={(offset) => apply({ ...filters, offset })}
              />
            </>
          )}
        </>
      )}
      {tab === "browse" && !detail && (
        <div className="catalog-create">
          <span>要下载服务端核心或整合包？</span>
          <button onClick={ctx.openCreation}>
            新建服务端
            <ChevronRight size={15} />
          </button>
        </div>
      )}
    </div>
  );
}
export function DownloadCenter({ ctx }: { ctx: PageContext }) {
  const target = useCallback(
    async (): Promise<Target> =>
      ctx.id && !ctx.remote ? ctx.rpc("details") : {},
    [ctx],
  );
  const [facts, retry] = useRead(target);
  if (!facts)
    return (
      <Feedback data={undefined} retry={retry} waiting="正在确认当前服务器…" />
    );
  return (
    <Explorer
      ctx={ctx}
      target={"value" in facts ? facts.value : {}}
      targetError={"error" in facts ? facts.error : undefined}
    />
  );
}
