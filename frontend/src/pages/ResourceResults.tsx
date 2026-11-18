import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { ChevronRight } from "lucide-react";
import {
  categoryToWire, type ResourceProject, type ResourceQueryResult, type ResourceSource,
} from "../lib/acquisition";
import { getErrorMessage } from "../lib/gateway";
import { nativeResourceGateway as gateway } from "../lib/nativeResourceGateway";
import type { ResourceCategory } from "./NativeResourceSearch";
import { ProjectCover, ProjectMetrics, ProjectTitle } from "./ResourceProjectSummary";

type OpenProject = (project: ResourceProject, row: HTMLButtonElement) => void;

const ResourceRow = memo(function ResourceRow({
  item, onOpen,
}: { item: ResourceProject; onOpen: OpenProject }) {
  return (
    <li>
      <button className="catalog-row" onClick={(event) => onOpen(item, event.currentTarget)}>
        <ProjectCover project={item} />
        <span className="catalog-row-content">
          <ProjectTitle project={item} />
          {item.summary && (
            <span className="catalog-row-summary" title={item.summary}>{item.summary}</span>
          )}
          <ProjectMetrics project={item} />
        </span>
        <ChevronRight className="catalog-row-arrow" size={17} aria-hidden="true" />
      </button>
    </li>
  );
});

export default function ResourceResults({
  category, label, source, query, game, loader, matching, browsing, onOpen, onClear,
}: {
  category: ResourceCategory;
  label: string;
  source: ResourceSource;
  query: string;
  game?: string;
  loader?: string;
  matching: boolean;
  browsing: boolean;
  onOpen: OpenProject;
  onClear: () => void;
}) {
  const [request, setRequest] = useState({ offset: 0 });
  const [results, setResults] = useState<ResourceQueryResult | null>(null);
  const [error, setError] = useState("");
  const end = useRef<HTMLDivElement>(null);
  const pending = results?.page.offset !== request.offset;

  useLayoutEffect(() => {
    end.current?.closest(".center-pane")?.scrollTo(0, 0);
  }, []);

  useEffect(() => {
    let active = true;
    async function load() {
      try {
        const page = await gateway.search({
          category: categoryToWire[category], source, search: query,
          game_version: game, loader, page: { offset: request.offset, limit: 20 },
        });
        if (!active) return;
        if (page.page.offset !== request.offset || !(page.page.limit > 0))
          throw new Error("资源来源返回了无效的分页位置");
        setResults((previous) => {
          const items = previous?.items ?? [];
          const seen = new Set(items.map((item) => item.project_id));
          const additions = page.items.filter((item) => {
            if (seen.has(item.project_id)) return false;
            seen.add(item.project_id);
            return true;
          });
          return { ...page, items: [...items, ...additions] };
        });
      } catch (cause) {
        if (active) setError(getErrorMessage(cause));
      }
    }
    void load();
    return () => { active = false; };
  }, [category, source, query, game, loader, request]);

  const page = results?.page;
  useEffect(() => {
    const marker = end.current;
    if (!marker || !browsing || pending || error || !page?.has_more) return;
    const observer = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting)
        setRequest((current) => current.offset === page.offset
          ? { offset: page.offset + page.limit }
          : current);
    }, { root: marker.closest(".center-pane"), rootMargin: "0px 0px 600px 0px" });
    observer.observe(marker);
    return () => observer.disconnect();
  }, [page, browsing, pending, error]);

  return (
    <>
      {results && results.items.length > 0 && (
        <ul className="catalog-list" aria-label={query ? "搜索结果" : `热门${label}`}>
          {results.items.map((item) => <ResourceRow key={item.project_id} item={item} onOpen={onOpen} />)}
        </ul>
      )}
      {!pending && !page?.has_more && !results?.items.length && (
        <div className="catalog-state" role="status">
          <strong>没有找到{label}</strong>
          <p>{query || matching
            ? "换个名称，或清除筛选看看热门项目。"
            : "来源暂未返回项目，请稍后再试。"}</p>
          {(query || matching) && <button className="button" onClick={onClear}>查看全部热门</button>}
        </div>
      )}
      <div ref={end} className="catalog-page-end">
        {error ? (
          <div className="catalog-state">
            <p role="alert">{request.offset ? "下一页加载失败" : "资源目录暂时无法读取"}：{error}</p>
            <button className="button" onClick={() => {
              setError("");
              setRequest({ ...request });
            }}>重试</button>
            {source === "curseforge-v1" && (
              <a className="button" href="#settings?section=sources">CurseForge 设置</a>
            )}
          </div>
        ) : (
          <p role="status">{pending && (request.offset ? `正在加载更多${label}…` : `正在加载${label}…`)}</p>
        )}
      </div>
    </>
  );
}
