import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Archive, FolderDown, Search, X } from "lucide-react";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import {
  type ResourceProject,
} from "../lib/acquisition";
import {
  downloadCategories,
  type CatalogSource,
  type DownloadCategory,
} from "../lib/downloadCenter";
import ResourceResults from "./ResourceResults";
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
  source: CatalogSource;
  onSourceChange: (source: CatalogSource) => void;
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
    revision: 0,
    matching: Boolean(instanceId) && !pack,
  });
  const [project, setProject] = useState<ResourceProject | null>(null);
  const [tool, setTool] = useState<"manage" | "import" | null>(null);
  const returnTo = useRef<{ row: HTMLButtonElement; scrollTop: number }>(null);
  const packDraft = useRef<PackDraft | null>(null);
  const { query, matching } = criteria;
  const game = matching ? targetGame : undefined;
  const loader = matching && category === "mod" ? targetLoader : undefined;
  const awaitingTarget = matching && store.loading;

  const openProject = useCallback((item: ResourceProject, row: HTMLButtonElement) => {
    returnTo.current = { row, scrollTop: row.closest(".center-pane")?.scrollTop ?? 0 };
    setProject(item);
  }, []);

  useLayoutEffect(() => {
    if (!project && returnTo.current) {
      const { row, scrollTop } = returnTo.current;
      row.closest(".center-pane")?.scrollTo(0, scrollTop);
      row.focus({ preventScroll: true });
      returnTo.current = null;
    }
  }, [project]);
  useEffect(() => {
    if (!visible) setTool(null);
  }, [visible]);

  function search(query: string, compatible = matching) {
    setCriteria((old) => ({ query, matching: compatible, revision: old.revision + 1 }));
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
                const selected = event.target.value as CatalogSource;
                if (selected === source) return;
                onSourceChange(selected);
                search(query);
              }}
            >
              <option value="all">全部</option>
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
            !query && <span>{source === "all" ? "按各来源热度交错排列" : "按下载量排序"}</span>
          )}
        </div>
        {awaitingTarget ? (
          <p className="catalog-state" role="status">正在读取实例…</p>
        ) : (
          <ResourceResults
            key={JSON.stringify([source, game, loader, criteria.revision])}
            category={category}
            label={label}
            source={source}
            query={query}
            game={game}
            loader={loader}
            matching={matching}
            browsing={visible && !project && !tool}
            onOpen={openProject}
            onClear={() => {
              setText("");
              search("", false);
            }}
          />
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
