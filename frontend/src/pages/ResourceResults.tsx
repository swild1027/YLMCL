import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { ChevronRight } from "lucide-react";
import {
  categoryToWire, type ResourceProject, type ResourceQueryResult, type ResourceSource,
} from "../lib/acquisition";
import { getErrorMessage } from "../lib/gateway";
import type { CatalogSource } from "../lib/downloadCenter";
import { nativeResourceGateway as gateway } from "../lib/nativeResourceGateway";
import { sourceLabel } from "../lib/resourcePresentation";
import type { ResourceCategory } from "./NativeResourceSearch";
import { ProjectCover, ProjectMetrics, ProjectTags, ProjectTitle } from "./ResourceProjectSummary";

type OpenProject = (project: ResourceProject, row: HTMLButtonElement) => void;
type Cursor = { source: ResourceSource; offset: number };
type SourceFailure = Cursor & { message: string };
type Catalog = {
  completed: Cursor[];
  batches: ResourceProject[][];
  next: Cursor[];
  failures: SourceFailure[];
};
const sources: ResourceSource[] = ["modrinth-v2", "curseforge-v1"];
const projectKey = (item: ResourceProject) => `${item.source_id}:${item.project_id}`;

function newBatch(pages: ResourceQueryResult[], seen: Record<ResourceSource, Set<string>>) {
  const items: ResourceProject[] = [];
  const length = Math.max(0, ...pages.map((page) => page.items.length));
  for (let rank = 0; rank < length; rank++) {
    for (const page of pages) {
      const item = page.items[rank];
      if (!item || seen[item.source_id].has(item.project_id)) continue;
      items.push(item);
      seen[item.source_id].add(item.project_id);
    }
  }
  return items;
}

const ResourceRow = memo(function ResourceRow({
  item, onOpen,
}: { item: ResourceProject; onOpen: OpenProject }) {
  return (
    <li>
      <button className="catalog-row" onClick={(event) => onOpen(item, event.currentTarget)}>
        <ProjectCover project={item} />
        <span className="catalog-row-content">
          <ProjectTitle project={item} />
          <ProjectTags project={item} />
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

const ResourceBatch = memo(function ResourceBatch({ items, onOpen }: {
  items: ResourceProject[]; onOpen: OpenProject;
}) {
  return <>{items.map((item) => <ResourceRow key={projectKey(item)} item={item} onOpen={onOpen} />)}</>;
});

export default function ResourceResults({
  category, label, source, query, game, loader, matching, browsing, onOpen, onClear,
}: {
  category: ResourceCategory;
  label: string;
  source: CatalogSource;
  query: string;
  game?: string;
  loader?: string;
  matching: boolean;
  browsing: boolean;
  onOpen: OpenProject;
  onClear: () => void;
}) {
  const [request, setRequest] = useState<Cursor[]>(() =>
    (source === "all" ? sources : [source]).map((source) => ({ source, offset: 0 })),
  );
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [seen] = useState<Record<ResourceSource, Set<string>>>(() => ({
    "modrinth-v2": new Set(), "curseforge-v1": new Set(),
  }));
  const end = useRef<HTMLDivElement>(null);
  const pending = catalog?.completed !== request;

  useLayoutEffect(() => {
    end.current?.closest(".center-pane")?.scrollTo(0, 0);
  }, []);

  useEffect(() => {
    let active = true;
    const limit = source === "all" ? 10 : 20;
    void Promise.allSettled(request.map(async ({ source, offset }) => {
      const result = await gateway.search({
        category: categoryToWire[category], source, search: query,
        game_version: game, loader, page: { offset, limit },
      });
      if (result.page.offset !== offset || !(result.page.limit > 0))
        throw new Error("资源来源返回了无效的分页位置");
      return result;
    })).then((responses) => {
      if (!active) return;
      const requested = new Set(request.map((cursor) => cursor.source));
      const additions = newBatch(responses.flatMap((response) =>
        response.status === "fulfilled" ? [response.value] : []), seen);
      setCatalog((previous) => {
        const next = previous?.next.filter((cursor) => !requested.has(cursor.source)) ?? [];
        const failures = previous?.failures.filter((entry) => !requested.has(entry.source)) ?? [];
        responses.forEach((response, index) => {
          const cursor = request[index];
          if (response.status === "rejected") {
            failures.push({ ...cursor, message: getErrorMessage(response.reason) });
            return;
          }
          const { page } = response.value;
          if (page.has_more) next.push({ source: cursor.source, offset: page.offset + page.limit });
        });
        const batches = previous?.batches ?? [];
        return { completed: request, batches: additions.length ? [...batches, additions] : batches, next, failures };
      });
    });
    return () => { active = false; };
  }, [category, source, query, game, loader, request, seen]);

  useEffect(() => {
    const marker = end.current;
    if (!marker || !browsing || pending || !catalog?.next.length) return;
    const observer = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting)
        setRequest((current) => current === catalog.completed ? catalog.next : current);
    }, { root: marker.closest(".center-pane"), rootMargin: "0px 0px 600px 0px" });
    observer.observe(marker);
    return () => observer.disconnect();
  }, [catalog, browsing, pending]);

  const failures = catalog?.failures ?? [];

  const renderFailure = (failure: SourceFailure) => (
        <div className="catalog-source-warning" key={failure.source}>
          <p role="alert">
            {sourceLabel(failure.source)} {failure.offset ? "下一页加载失败" : "资源目录暂时无法读取"}：{failure.message}
          </p>
          <button className="button" disabled={pending} onClick={() => {
            setRequest((current) => current === catalog?.completed ? [failure] : current);
          }}>重试</button>
          {failure.source === "curseforge-v1" && (
            <a className="button" href="#settings?section=sources">CurseForge 设置</a>
          )}
        </div>
      );

  return (
    <>
      {failures.filter((entry) => entry.offset === 0).map(renderFailure)}
      {catalog && catalog.batches.length > 0 && (
        <ul className="catalog-list" aria-label={query ? "搜索结果" : `热门${label}`}>
          {catalog.batches.map((items) => <ResourceBatch key={projectKey(items[0])} items={items} onOpen={onOpen} />)}
        </ul>
      )}
      {!pending && !catalog?.next.length && !catalog?.batches.length && !failures.length && (
        <div className="catalog-state" role="status">
          <strong>没有找到{label}</strong>
          <p>{query || matching
            ? "换个名称，或清除筛选看看热门项目。"
            : "来源暂未返回项目，请稍后再试。"}</p>
          {(query || matching) && <button className="button" onClick={onClear}>查看全部热门</button>}
        </div>
      )}
      <div ref={end} className="catalog-page-end">
        {failures.filter((entry) => entry.offset > 0).map(renderFailure)}
        <p role="status">{pending && (catalog?.batches.length ? `正在加载更多${label}…` : `正在加载${label}…`)}</p>
      </div>
    </>
  );
}
