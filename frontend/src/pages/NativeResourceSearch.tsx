import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Archive, ChevronRight, FolderDown, Search, X } from "lucide-react";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { nativeResourceGateway as gateway } from "../lib/nativeResourceGateway";
import {
  categoryToWire,
  type ResourceProject,
  type ResourceQueryResult,
  type ResourceSource,
} from "../lib/acquisition";
import {
  downloadCategories,
  type DownloadCategory,
} from "../lib/downloadCenter";
import { getErrorMessage } from "../lib/gateway";
import {
  ProjectCover,
  ProjectMetrics,
  ProjectTitle,
} from "./ResourceProjectSummary";
import ResourceDetail from "./ResourceDetail";
import { ImportLocalPack, InstalledResourceDialog } from "./ResourceTools";

export type ResourceCategory = Exclude<DownloadCategory, "game" | "tasks">;
export type PackDraft = { key: string; instanceId: string };

export default function NativeResourceSearch({
  category,
  instanceId,
  visible,
  source,
  onSourceChange,
  onOpenJob,
}: {
  category: ResourceCategory;
  instanceId: string;
  visible: boolean;
  source: ResourceSource;
  onSourceChange: (source: ResourceSource) => void;
  onOpenJob: (id: string) => void;
}) {
  const store = useNativeInstances();
  const target = store.instances.find(
    (entry) => entry.id === instanceId && entry.installed,
  );
  const activeInstance = instanceId
    ? target
    : store.selectedInstance?.installed ? store.selectedInstance : null;
  const targetGame = target?.components.find(
    (entry) => entry.id === "game",
  )?.version;
  const targetLoader = target?.components.find(
    (entry) => entry.id !== "game",
  )?.id;
  const label = downloadCategories.find(([id]) => id === category)![1];
  const pack = category === "modpack";
  const [text, setText] = useState("");
  const [criteria, setCriteria] = useState({
    query: "",
    offset: 0,
    matching: Boolean(instanceId) && !pack,
  });
  const [results, setResults] = useState<ResourceQueryResult | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [project, setProject] = useState<ResourceProject | null>(null);
  const [tool, setTool] = useState<"manage" | "import" | null>(null);
  const returnTo = useRef<{ row: HTMLButtonElement; scrollTop: number }>(null);
  const packDraft = useRef<PackDraft | null>(null);
  const { query, offset, matching } = criteria;
  const game = matching ? targetGame : undefined;
  const loader = matching && category === "mod" ? targetLoader : undefined;
  const awaitingTarget = matching && store.loading;

  useEffect(() => {
    if (awaitingTarget) return;
    let active = true;
    setLoading(true);
    setError("");
    void gateway
      .search({
        source,
        category: categoryToWire[category],
        search: query,
        game_version: game,
        loader,
        page: { offset, limit: 20 },
      })
      .then((value) => {
        if (active)
          setResults((previous) => ({
            ...value,
            items:
              offset && previous
                ? [...previous.items, ...value.items]
                : value.items,
          }));
      })
      .catch((cause) => {
        if (active) setError(getErrorMessage(cause));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [category, criteria, source, query, game, loader, offset, awaitingTarget]);

  useLayoutEffect(() => {
    if (!project && returnTo.current) {
      const { row, scrollTop } = returnTo.current;
      row.closest(".main-content")?.scrollTo(0, scrollTop);
      row.focus({ preventScroll: true });
      returnTo.current = null;
    }
  }, [project]);
  useEffect(() => {
    if (!visible) setTool(null);
  }, [visible]);

  function search(query: string, compatible = matching) {
    setLoading(true);
    setResults(null);
    setCriteria({ query, matching: compatible, offset: 0 });
  }

  return (
    <section aria-label={`${label}目录`} className="community-catalog">
      <div hidden={Boolean(project)}>
        <header className="catalog-heading">
          <div>
            <h2>{label}</h2>
            {pack && <p>安装到独立的游戏实例。</p>}
          </div>
          <button
            className="button catalog-tool"
            onClick={() => setTool(pack ? "import" : "manage")}
          >
            {pack ? (
              <FolderDown size={16} aria-hidden="true" />
            ) : (
              <Archive size={16} aria-hidden="true" />
            )}
            {pack ? "导入本地整合包" : "已安装资源"}
          </button>
        </header>
        <form
          className="catalog-search"
          role="search"
          onSubmit={(event) => {
            event.preventDefault();
            search(text.trim());
          }}
        >
          <div className="catalog-search-input">
            <Search size={18} aria-hidden="true" />
            <input
              type="search"
              aria-label={`搜索${label}`}
              value={text}
              placeholder="搜索中文或英文名称"
              onChange={(event) => setText(event.target.value)}
            />
            {(text || query) && (
              <button
                type="button"
                className="catalog-search-clear"
                aria-label="清除搜索"
                onClick={() => {
                  setText("");
                  search("");
                }}
              >
                <X size={16} aria-hidden="true" />
              </button>
            )}
          </div>
          <button className="button" type="submit">
            搜索
          </button>
          <label className="catalog-source">
            <span>来源</span>
            <select
              aria-label="来源"
              value={source}
              onChange={(event) => {
                const selected = event.target.value as ResourceSource;
                if (selected === source) return;
                onSourceChange(selected);
                search(query);
              }}
            >
              <option value="modrinth-v2">Modrinth</option>
              <option value="curseforge-v1">CurseForge</option>
            </select>
          </label>
        </form>
        {instanceId && !target && !store.loading && !pack && (
          <p className="catalog-scope-note" role="status">
            原实例当前不可用于安装。你仍可浏览资源，安装时重新选择目标。
          </p>
        )}
        <div className="catalog-results-heading">
          <h3>{query ? "搜索结果" : `热门${label}`}</h3>
          {target && !pack ? (
            <label className="catalog-compatible">
              <input
                type="checkbox"
                checked={matching}
                onChange={(event) => search(query, event.target.checked)}
              />
              仅看适配「{target.name}」的资源
            </label>
          ) : (
            !query && <span>按下载量排序</span>
          )}
        </div>
        {loading && !results && (
          <p className="catalog-state" role="status">
            正在加载{label}…
          </p>
        )}
        {error && (
          <div className="catalog-state">
            <p role="alert">资源目录暂时无法读取：{error}</p>
            <button
              className="button"
              onClick={() => setCriteria({ ...criteria })}
            >
              重试
            </button>
            {source === "curseforge-v1" && (
              <a className="button" href="#settings?section=sources">CurseForge 设置</a>
            )}
          </div>
        )}
        {!error && !loading && !results?.items.length && (
          <div className="catalog-state" role="status">
            <strong>没有找到{label}</strong>
            <p>
              {query || matching
                ? "换个名称，或清除筛选看看热门项目。"
                : "来源暂未返回项目，请稍后再试。"}
            </p>
            {(query || matching) && (
              <button
                className="button"
                onClick={() => {
                  setText("");
                  search("", false);
                }}
              >
                查看全部热门
              </button>
            )}
          </div>
        )}
        {Boolean(results?.items.length) && (
          <ul
            className="catalog-list"
            aria-label={query ? "搜索结果" : `热门${label}`}
          >
            {results?.items.map((item) => (
              <li key={item.project_id}>
                <button
                  className="catalog-row"
                  onClick={(event) => {
                    const row = event.currentTarget;
                    returnTo.current = {
                      row,
                      scrollTop: row.closest(".main-content")?.scrollTop ?? 0,
                    };
                    setProject(item);
                  }}
                >
                  <ProjectCover project={item} />
                  <span className="catalog-row-content">
                    <ProjectTitle project={item} />
                    {item.summary && (
                      <span
                        className="catalog-row-summary"
                        title={item.summary}
                      >
                        {item.summary}
                      </span>
                    )}
                    <ProjectMetrics project={item} />
                  </span>
                  <ChevronRight
                    className="catalog-row-arrow"
                    size={17}
                    aria-hidden="true"
                  />
                </button>
              </li>
            ))}
          </ul>
        )}
        {results?.page.has_more && !error && (
          <button
            className="button catalog-more"
            disabled={loading}
            onClick={() =>
              setCriteria({
                ...criteria,
                offset: results.page.offset + results.page.limit,
              })
            }
          >
            {loading ? "正在加载…" : `查看更多${label}`}
          </button>
        )}
      </div>
      {project && (
        <ResourceDetail
          project={project}
          category={category}
          instanceId={instanceId}
          preferredGame={
            activeInstance?.components.find((entry) => entry.id === "game")
              ?.version
          }
          preferredLoader={
            category === "mod"
              ? activeInstance?.components.find((entry) => entry.id !== "game")
                  ?.id
              : undefined
          }
          packDraft={packDraft}
          visible={visible}
          onBack={() => setProject(null)}
          onOpenJob={onOpenJob}
        />
      )}
      {visible && tool === "manage" && (
        <InstalledResourceDialog
          instanceId={instanceId}
          onClose={() => setTool(null)}
        />
      )}
      {visible && tool === "import" && (
        <ImportLocalPack onClose={() => setTool(null)} onOpenJob={onOpenJob} />
      )}
    </section>
  );
}
