import VersionChoice from "../../components/VersionChoice";
import { TransferProgress } from "./TransferProgress";
import { actionHint } from "../../lib/actionHints";
import { useCallback, useLayoutEffect, useRef, useState } from "react";
import {
  ChevronRight,
  Layers,
  Package,
  Puzzle,
  Search,
  Server,
} from "lucide-react";
import type { ResourceProject } from "../../lib/acquisition";
import { ProjectResults } from "./ProjectResults";
import { reserveScrollRoom } from "./scrollRoom";
import type { PageContext } from "../contract";
import { Releases } from "./ReleaseFiles";
import { Saved } from "./DownloadShelf";
import {
  families,
  titles,
  labels,
  automatic,
  useRead,
  Feedback,
  type Family,
  type Target,
  type Filters,
  useCatalogActions,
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
  const source = filters.source;
  const [manualGame, setManualGame] = useState(false);
  const readVersions = useCallback(() => ctx.rpc("gameVersions"), [ctx]);
  const [versionList, retryVersions] = useRead(readVersions);
  const releases =
    versionList && "value" in versionList
      ? versionList.value.versions
          .filter((v) => v.kind === "release")
          .map((v) => v.id)
      : [];
  const gameFacts = new Map(versionList && "value" in versionList
    ? versionList.value.versions.map(v => [v.id,{channel:v.kind,published:v.released}] as const)
    : []);
  const { notice, setNotice, busy, revision, operate } = useCatalogActions();
  const region = useRef<HTMLDivElement>(null);
  const returnTo = useRef<{ button: HTMLButtonElement; top: number } | null>(
    null,
  );
  const [criteriaRevision, revise] = useState(0);
  const openProject = useCallback(
    (project: ResourceProject, button: HTMLButtonElement) => {
      returnTo.current = {
        button,
        top: button.closest("main")?.scrollTop ?? 0,
      };
      setNotice(undefined);
      select(project);
    },
    [setNotice],
  );
  useLayoutEffect(() => {
    if (tab !== "browse" || !returnTo.current) return;
    if (detail) {
      const heading = region.current
        ?.closest(".suite-catalog")
        ?.querySelector<HTMLElement>(".catalog-back");
      heading?.focus({ preventScroll: true });
      heading?.scrollIntoView({ block: "nearest" });
    } else {
      const { button, top } = returnTo.current;
      button.closest("main")?.scrollTo(0, top);
      button.focus({ preventScroll: true });
      returnTo.current = null;
    }
  }, [detail, tab]);
  function apply(next: Filters) {
    reserveScrollRoom(region.current);
    revise((n) => n + 1);
    remembered.set(ctx.id, next);
    change(next);
    select(undefined);
    setNotice(undefined);
  }
  const search = (patch: Partial<Filters> = {}) =>
    apply({
      ...filters,
      term: term.trim(),
      game: game.trim(),
      ...patch,
    });
  return (
    <div className="suite-catalog">
      <div className="catalog-scope-bar">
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
      </div>
      {tab === "browse" && <TransferProgress ctx={ctx} starting={busy} />}
      {notice && (
        <div
          role={notice.kind === "error" ? "alert" : "status"}
          className="catalog-notice"
        >
          <span>{notice.text}</span>
          {notice.kind === "staged" && (
            <button onClick={ctx.openPlugins}>管理待安装项</button>
          )}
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
          catalogVersions={releases}
          gameFacts={gameFacts}
          filters={filters}
          target={target}
          back={() => select(undefined)}
          operate={operate}
          busy={busy}
        />
      ) : null}
      <div hidden={tab !== "browse" || !!detail}>
        <div className="catalog-kinds">
          {(Object.keys(titles) as Family[]).map((k) => {
            const Icon =
              k === "plugin" ? Puzzle : k === "mod" ? Package : Layers;
            return (
              <button
                key={k}
                aria-pressed={k === filters.group}
                onClick={() => {
                  if (k === filters.group) return;
                  const preset = automatic(target);
                  search({
                    group: k,
                    loader: preset.group === k ? preset.loader : families[k][0],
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
              !e.defaultPrevented &&
              !e.nativeEvent.isComposing &&
              e.target instanceof HTMLInputElement &&
              !e.target.closest(".version-picker")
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
          <select
            aria-label="资源来源"
            value={source}
            onChange={(e) =>
              search({
                source: e.target.value as Filters["source"],
              })
            }
          >
            <option value="all">全部来源</option>
            <option value="modrinth-v2">Modrinth</option>
            <option value="curseforge-v1">CurseForge</option>
          </select>
          <select
            disabled={filters.group === "data"}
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
          <VersionChoice facts={gameFacts} label="Minecraft 版本筛选" value={manualGame ? "@manual" : filters.game}
            first={{value:"",label:"全部 MC 版本"}} last={{value:"@manual",label:"手动输入版本…"}}
            versions={[...new Set([target.version,filters.game,...releases])].filter((v): v is string => !!v)}
            onChange={next => {
              setManualGame(next === "@manual");
              if (next !== "@manual") { typeGame(next); search({game:next}); }
            }} />
          {manualGame && (
            <input
              className="catalog-game"
              {...actionHint(
                "这里填 Minecraft 的游戏版本，不是插件或加载器版本。留空可跨版本浏览。",
              )}
              aria-label="手动输入 Minecraft 版本"
              placeholder="如 1.20.1"
              value={game}
              maxLength={64}
              onChange={(e) => typeGame(e.target.value)}
            />
          )}
          <button className="primary" type="button" onClick={() => search()}>
            搜索
          </button>
        </div>
        {!versionList ? (
          <small role="status">正在读取游戏版本…</small>
        ) : (
          "error" in versionList && (
            <p role="alert">
              版本列表未载入：{versionList.error}。仍可手动输入。{" "}
              <button onClick={retryVersions}>重试版本列表</button>
            </p>
          )
        )}
        <div className="catalog-file-filter">
          <h2>{filters.term ? "搜索结果" : "热门" + titles[filters.group]}</h2>
          <small>
            {source === "all"
              ? "全部来源"
              : source === "curseforge-v1"
                ? "CurseForge"
                : "Modrinth"}
            {filters.game ? " · " + filters.game : " · 全部版本"} ·{" "}
            {labels[filters.loader]}
          </small>
        </div>
        {source === "curseforge-v1" && (
          <p className="catalog-caption">
            {filters.group === "plugin"
              ? "来自 CurseForge 的 Bukkit 插件目录。未标注具体核心时，请核对作者说明；仅提供所选 Minecraft 版本的 JAR。"
              : filters.group === "data"
                ? "来自 CurseForge 的数据包目录。下载后可自行放入目标世界，不会自动安装。"
                : "按游戏版本和加载器查找；来源未声明服务端兼容性时，请核对作者说明。仅客户端的已标记文件不会提供下载。"}
          </p>
        )}
        <div ref={region} className="catalog-results-region">
          <ProjectResults
            key={criteriaRevision}
            ctx={ctx}
            filters={filters}
            browsing={tab === "browse" && !detail}
            open={openProject}
          />
        </div>
      </div>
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
