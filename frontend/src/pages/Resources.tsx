import { useDeferredValue, useEffect, useMemo, useState } from "react";
import {
  ArrowDownToLine,
  ArrowUpRight,
  Box,
  CircleAlert,
  Search,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { getErrorMessage } from "../lib/gateway";
import { gateway } from "../lib/runtimeGateway";
import { useLauncher } from "../lib/store";
import type { Resource } from "../lib/types";
import { VirtualList } from "../components/VirtualList";
import "./secondary.css";

const categories = [
  ["all", "全部资源"],
  ["modpack", "整合包"],
  ["mod", "模组"],
  ["shader", "光影"],
  ["resourcepack", "资源包"],
  ["datapack", "数据包"],
] as const;
type Category = (typeof categories)[number][0];
const number = new Intl.NumberFormat("zh-CN", {
  notation: "compact",
  maximumFractionDigits: 1,
});

export default function Resources({
  notify,
}: {
  notify: (message: string) => void;
}) {
  const { refresh } = useLauncher();
  const [resources, setResources] = useState<Resource[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [query, setQuery] = useState("");
  const deferredQuery = useDeferredValue(query);
  const [category, setCategory] = useState<Category>("all");
  const [sort, setSort] = useState("popular");
  const [source, setSource] = useState("all");
  const [loader, setLoader] = useState("all");
  const [version, setVersion] = useState("all");
  const [selected, setSelected] = useState<Resource | null>(null);
  const [installing, setInstalling] = useState(false);
  const [installError, setInstallError] = useState("");
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    setSelected(null);
    setInstallError("");
  }, [deferredQuery, source, loader, version]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError("");
    void gateway
      .listResources()
      .then((items) => {
        if (!cancelled) setResources(items);
      })
      .catch((cause) => {
        if (!cancelled) setError(getErrorMessage(cause));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [revision]);

  const filtered = useMemo(() => {
    const search = deferredQuery.trim().toLocaleLowerCase();
    return resources
      .filter(
        (resource) =>
          (category === "all" || resource.category === category) &&
          (source === "all" || resource.source === source) &&
          (loader === "all" ||
            resource.loaders?.some((value) => value === loader)) &&
          (version === "all" ||
            resource.version.split(/[,\s]+/).includes(version)) &&
          `${resource.name} ${resource.author} ${resource.description}`
            .toLocaleLowerCase()
            .includes(search),
      )
      .sort((a, b) =>
        sort === "name"
          ? a.name.localeCompare(b.name)
          : b.downloads - a.downloads,
      );
  }, [resources, deferredQuery, category, sort, source, loader, version]);
  const versions = useMemo(
    () =>
      [
        ...new Set(
          resources
            .flatMap((resource) => resource.version.split(/[,\s]+/))
            .filter(Boolean),
        ),
      ].sort((a, b) => b.localeCompare(a, undefined, { numeric: true })),
    [resources],
  );

  async function install(resource: Resource) {
    setInstalling(true);
    setInstallError("");
    try {
      await gateway.installResource(resource.id);
      await refresh();
      notify(`${resource.name} 已加入模拟下载`);
    } catch (cause) {
      setInstallError(getErrorMessage(cause));
    } finally {
      setInstalling(false);
    }
  }

  function choose(resource: Resource) {
    setSelected(resource);
    setInstallError("");
  }

  return (
    <section
      className="secondary-page resources-page"
      aria-labelledby="resources-title"
    >
      <header className="page-header secondary-header">
        <div>
          <p className="eyebrow">为世界添一点不同</p>
          <h1 id="resources-title">发现资源</h1>
          <p className="secondary-intro">
            从一次小小的改变，到一个全新的世界。
          </p>
        </div>
        <span className="secondary-counter">
          <Box size={16} aria-hidden="true" />
          资源目录
        </span>
      </header>
      {gateway.mode === "preview" && (
        <p className="preview-note">
          <span className="status-dot" />
          示例资源目录 · 筛选与安装流程使用本地模拟数据。
        </p>
      )}

      <div className="resource-filters">
        <label className="resource-search">
          <Search size={17} aria-hidden="true" />
          <span className="sr-only">搜索资源名称、作者或描述</span>
          <input
            type="search"
            placeholder="搜索整合包、模组、光影…"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
          {query && (
            <button
              type="button"
              className="icon-button"
              aria-label="清空资源搜索"
              onClick={() => setQuery("")}
            >
              <X size={15} aria-hidden="true" />
            </button>
          )}
        </label>
        <label className="resource-sort">
          <SlidersHorizontal size={15} aria-hidden="true" />
          <span className="sr-only">资源排序</span>
          <select
            value={sort}
            onChange={(event) => setSort(event.target.value)}
          >
            <option value="popular">热门优先</option>
            <option value="name">名称排序</option>
          </select>
        </label>
      </div>
      <div className="resource-filter-selects">
        <label>
          来源
          <select
            className="field"
            aria-label="资源来源"
            value={source}
            onChange={(event) => setSource(event.target.value)}
          >
            <option value="all">全部来源</option>
            <option value="modrinth">Modrinth</option>
            <option value="curseforge">CurseForge</option>
          </select>
        </label>
        <label>
          游戏版本
          <select
            className="field"
            aria-label="资源游戏版本"
            value={version}
            onChange={(event) => setVersion(event.target.value)}
          >
            <option value="all">全部版本</option>
            {versions.map((value) => (
              <option key={value} value={value}>
                {value}
              </option>
            ))}
          </select>
        </label>
        <label>
          加载器
          <select
            className="field"
            aria-label="资源加载器"
            value={loader}
            onChange={(event) => setLoader(event.target.value)}
          >
            <option value="all">全部加载器</option>
            {["Vanilla", "Fabric", "Forge", "NeoForge", "Quilt"].map(
              (value) => (
                <option key={value} value={value}>
                  {value}
                </option>
              ),
            )}
          </select>
        </label>
      </div>
      <div className="secondary-toolbar">
        <div className="line-tabs" aria-label="资源类别">
          {categories.map(([value, label]) => (
            <button
              key={value}
              className={category === value ? "active" : ""}
              aria-pressed={category === value}
              onClick={() => {
                setCategory(value);
                setSelected(null);
              }}
            >
              {label}
            </button>
          ))}
        </div>
        <span className="filter-count" aria-live="polite">
          {loading ? "正在载入" : `${filtered.length} 个资源`}
        </span>
      </div>

      {error ? (
        <div className="secondary-empty resource-error">
          <CircleAlert size={26} aria-hidden="true" />
          <h2>资源目录未能载入</h2>
          <p>{error}</p>
          <button
            className="button"
            onClick={() => setRevision((value) => value + 1)}
          >
            重试
          </button>
        </div>
      ) : (
        <div
          className={`resource-workspace ${selected ? "has-selection" : ""}`}
        >
          {loading ? (
            <div
              className="resource-skeletons"
              aria-busy="true"
              aria-label="正在载入资源"
            >
              {Array.from({ length: 5 }, (_, index) => (
                <div className="resource-skeleton" key={index}>
                  <span />
                  <div>
                    <i />
                    <i />
                  </div>
                </div>
              ))}
            </div>
          ) : filtered.length ? (
            <VirtualList
              key={`${category}-${deferredQuery}-${sort}`}
              items={filtered}
              rowHeight={112}
              className="resource-virtual-list"
              ariaLabel="资源结果"
              renderItem={(resource: Resource) => (
                <article
                  className={`resource-row ${selected?.id === resource.id ? "selected" : ""}`}
                >
                  <div
                    className={`resource-art art-${resource.category}`}
                    aria-hidden="true"
                  >
                    <i />
                    <i />
                    <i />
                    <i />
                  </div>
                  <div className="resource-row-main">
                    <button
                      className="resource-name"
                      onClick={() => choose(resource)}
                      aria-expanded={selected?.id === resource.id}
                    >
                      {resource.name}
                      <ArrowUpRight size={14} aria-hidden="true" />
                    </button>
                    <span className="resource-author">{resource.author}</span>
                    <p>{resource.description}</p>
                  </div>
                  <div className="resource-row-meta">
                    <span>
                      {gateway.mode === "preview" ? (
                        "示例目录"
                      ) : (
                        <>
                          <ArrowDownToLine size={13} aria-hidden="true" />
                          {number.format(resource.downloads)}
                        </>
                      )}
                    </span>
                    <span>{resource.version}</span>
                  </div>
                </article>
              )}
            />
          ) : (
            <div className="secondary-empty">
              <Search size={28} strokeWidth={1.4} aria-hidden="true" />
              <h2>没有找到匹配的资源</h2>
              <p>试试其他名称，或切换资源类别。</p>
              <button
                className="button"
                onClick={() => {
                  setQuery("");
                  setCategory("all");
                  setSource("all");
                  setLoader("all");
                  setVersion("all");
                }}
              >
                清除筛选
              </button>
            </div>
          )}

          {selected && (
            <aside
              className="resource-detail"
              aria-label={`${selected.name}资源详情`}
            >
              <div className="resource-detail-top">
                <span>
                  {
                    categories.find(
                      ([value]) => value === selected.category,
                    )?.[1]
                  }
                </span>
                <button
                  className="icon-button"
                  aria-label="关闭资源详情"
                  onClick={() => setSelected(null)}
                >
                  <X size={17} aria-hidden="true" />
                </button>
              </div>
              <div
                className={`resource-detail-art art-${selected.category}`}
                aria-hidden="true"
              >
                <i />
                <i />
                <i />
                <i />
              </div>
              <h2>{selected.name}</h2>
              <p className="resource-detail-author">
                由 {selected.author} 制作
              </p>
              <p className="resource-description">{selected.description}</p>
              <dl>
                <div>
                  <dt>游戏版本</dt>
                  <dd>{selected.version}</dd>
                </div>
                <div>
                  <dt>资源来源</dt>
                  <dd>
                    {selected.source === "modrinth"
                      ? "Modrinth"
                      : selected.source === "curseforge"
                        ? "CurseForge"
                        : "本地"}
                    {gateway.mode === "preview" ? " 示例" : ""}
                  </dd>
                </div>
                <div>
                  <dt>加载器</dt>
                  <dd>{selected.loaders?.join(" / ") || "不限"}</dd>
                </div>
              </dl>
              <button
                className="button resource-install"
                onClick={() => void install(selected)}
                disabled={installing || gateway.mode !== "preview"}
              >
                <ArrowDownToLine size={16} aria-hidden="true" />
                {installing ? "正在提交…" : "安装资源"}
              </button>
              {installError && (
                <p className="inline-error" role="alert">
                  {installError}
                </p>
              )}
              <p className="resource-detail-hint">
                {gateway.mode === "preview"
                  ? "点击后加入模拟任务，可在下载管理中查看。"
                  : "安装前将检查游戏版本与加载器兼容性。"}
              </p>
            </aside>
          )}
        </div>
      )}
      <p className="secondary-footnote">
        资源仅在需要时载入，列表只渲染当前可见内容。
      </p>
    </section>
  );
}
