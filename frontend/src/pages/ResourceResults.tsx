import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { BookmarkCheck, BookmarkPlus, ChevronRight } from "lucide-react";
import {
  categoryToWire,
  type ResourceProject,
  type ResourceQueryResult,
  type ResourceSource,
} from "../lib/acquisition";
import { getErrorMessage } from "../lib/gateway";
import type { CatalogSource } from "../lib/downloadCenter";
import { nativeResourceGateway as gateway } from "../lib/nativeResourceGateway";
import { sourceLabel } from "../lib/resourcePresentation";
import type { ResourceCategory } from "./NativeResourceSearch";
import {
  ProjectCover,
  ProjectMetrics,
  ProjectTags,
  ProjectTitle,
} from "./ResourceProjectSummary";

type OpenProject = (project: ResourceProject, row: HTMLButtonElement) => void;
type SaveProject = (project: ResourceProject) => void;
type Cursor = { source: ResourceSource; offset: number };
type SourceFailure = Cursor & { message: string };
type SourcePage = Cursor & {
  state: "ready" | "loading" | "failed" | "done" | "paused";
  emptyPages: number;
  message?: string;
};
type Catalog = { batches: ResourceProject[][]; pages: SourcePage[] };
const sources: ResourceSource[] = ["modrinth-v2", "curseforge-v1"];
export const projectKey = (item: ResourceProject) =>
  `${item.source_id}:${item.project_id}`;

function newBatch(
  pages: ResourceQueryResult[],
  seen: Record<ResourceSource, Set<string>>,
) {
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
  item,
  onOpen,
  onSave,
  saved,
}: {
  item: ResourceProject;
  onOpen: OpenProject;
  onSave: SaveProject;
  saved: boolean;
}) {
  return (
    <li className="catalog-save-row">
      <button
        className="catalog-row"
        onClick={(event) => onOpen(item, event.currentTarget)}
      >
        <ProjectCover project={item} />
        <span className="catalog-row-content">
          <ProjectTitle project={item} />
          <ProjectTags project={item} />
          {item.summary && (
            <span className="catalog-row-summary" title={item.summary}>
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
      <button
        className="catalog-save"
        type="button"
        title={saved ? "取消收藏" : "想试试"}
        aria-pressed={saved}
        aria-label={`想试试 ${item.localized_title ?? item.title}`}
        onClick={() => onSave(item)}
      >
        {saved ? <BookmarkCheck size={17} aria-hidden="true" /> : <BookmarkPlus size={17} aria-hidden="true" />}
      </button>
    </li>
  );
});

const ResourceBatch = memo(function ResourceBatch({
  items,
  savedKeys,
  onOpen,
  onSave,
}: {
  items: ResourceProject[];
  savedKeys: ReadonlySet<string>;
  onOpen: OpenProject;
  onSave: SaveProject;
}) {
  return (
    <>
      {items.map((item) => (
        <ResourceRow
          key={projectKey(item)}
          item={item}
          saved={savedKeys.has(projectKey(item))}
          onOpen={onOpen}
          onSave={onSave}
        />
      ))}
    </>
  );
});

export default function ResourceResults({
  category,
  label,
  source,
  query,
  game,
  loader,
  matching,
  browsing,
  savedKeys,
  onOpen,
  onSave,
  onClear,
}: {
  category: ResourceCategory;
  label: string;
  source: CatalogSource;
  query: string;
  game?: string;
  loader?: string;
  matching: boolean;
  browsing: boolean;
  savedKeys: ReadonlySet<string>;
  onOpen: OpenProject;
  onSave: SaveProject;
  onClear: () => void;
}) {
  // The parent keys a query by its criteria. An old response can only see its own lanes.
  const [lanes] = useState<SourcePage[]>(() =>
    (source === "all" ? sources : [source]).map((source) => ({
      source,
      offset: 0,
      state: "ready",
      emptyPages: 0,
    })),
  );
  const [catalog, setCatalog] = useState<Catalog>({
    batches: [],
    pages: lanes.map((lane) => ({ ...lane })),
  });
  const [seen] = useState<Record<ResourceSource, Set<string>>>(() => ({
    "modrinth-v2": new Set(),
    "curseforge-v1": new Set(),
  }));
  const received = useRef(new Map<ResourceSource, ResourceQueryResult>());
  const end = useRef<HTMLDivElement>(null);
  const frame = useRef(0);
  const live = useRef(false);
  const latency = useRef(250);
  const speed = useRef(0);
  const schedulePaint = useCallback(() => {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      const pages = lanes.flatMap(
        (lane) => received.current.get(lane.source) ?? [],
      );
      received.current.clear();
      const items = newBatch(pages, seen);
      const snapshot = lanes.map((lane) => ({ ...lane }));
      setCatalog((old) => ({
        pages: snapshot,
        batches: items.length ? [...old.batches, items] : old.batches,
      }));
    });
  }, [lanes, seen]);

  const fetchPage = useCallback(
    async (lane: SourcePage) => {
      if (
        lane.state === "loading" ||
        lane.state === "done" ||
        received.current.has(lane.source)
      )
        return;
      const { offset } = lane;
      lane.state = "loading";
      lane.message = undefined;
      schedulePaint();
      const start = performance.now();
      try {
        const result = await gateway.search({
          category: categoryToWire[category],
          source: lane.source,
          search: query,
          game_version: game,
          loader,
          page: { offset, limit: source === "all" ? 10 : 20 },
        });
        if (!live.current) return;
        const { page } = result;
        if (
          page.offset !== offset ||
          !Number.isSafeInteger(page.limit) ||
          page.limit <= 0
        )
          throw new Error("资源来源返回了无效的分页位置");
        if (
          result.items.some(
            (item) => item.source_id !== lane.source || !item.project_id,
          )
        )
          throw new Error("资源条目与请求的来源不一致");
        lane.emptyPages = result.items.every((item) =>
          seen[lane.source].has(item.project_id),
        )
          ? lane.emptyPages + 1
          : 0;
        latency.current = Math.min(
          1800,
          Math.max(100, performance.now() - start),
        );
        received.current.set(lane.source, result);
        lane.offset = offset + page.limit;
        lane.state = !page.has_more
          ? "done"
          : lane.emptyPages >= 2
            ? "paused"
            : "ready";
      } catch (cause) {
        if (!live.current) return;
        lane.state = "failed";
        lane.message = getErrorMessage(cause);
      }
      schedulePaint();
    },
    [source, category, query, game, loader, schedulePaint, seen],
  );

  useLayoutEffect(() => {
    live.current = true;
    end.current?.closest(".center-pane")?.scrollTo(0, 0);
    return () => {
      live.current = false;
      cancelAnimationFrame(frame.current);
      frame.current = 0;
    };
  }, []);

  useEffect(() => {
    const marker = end.current;
    const pane = marker?.closest(".center-pane");
    if (!marker || !pane || !browsing) return;
    let active = true;
    let lastY = pane.scrollTop;
    let lastTime = performance.now();
    let tick = 0;
    function check() {
      tick = 0;
      if (!active || !pane || !marker) return;
      const distance =
        marker.getBoundingClientRect().top -
        pane.getBoundingClientRect().bottom;
      const lead = Math.min(
        pane.clientHeight * 2,
        Math.max(600, speed.current * latency.current),
      );
      for (const page of catalog.pages) {
        const lane = lanes.find((entry) => entry.source === page.source);
        if (
          page.state === "ready" &&
          lane?.state === "ready" &&
          page.offset === lane.offset &&
          (lane.offset === 0 || distance <= lead)
        )
          void fetchPage(lane);
      }
    }
    function scroll() {
      if (!pane) return;
      const now = performance.now();
      speed.current = Math.max(
        0,
        (pane.scrollTop - lastY) / Math.max(16, now - lastTime),
      );
      lastY = pane.scrollTop;
      lastTime = now;
      if (!tick) tick = requestAnimationFrame(check);
    }
    const resize = new ResizeObserver(() => {
      if (!tick) tick = requestAnimationFrame(check);
    });
    resize.observe(pane);
    pane.addEventListener("scroll", scroll, { passive: true });
    queueMicrotask(check);
    return () => {
      active = false;
      resize.disconnect();
      cancelAnimationFrame(tick);
      pane.removeEventListener("scroll", scroll);
    };
  }, [catalog, lanes, browsing, fetchPage]);

  const failures = catalog.pages.filter(
    (page): page is SourcePage & SourceFailure =>
      page.state === "failed" && page.message !== undefined,
  );
  const pending = catalog.pages.some(
    (page) =>
      page.state === "loading" || (page.offset === 0 && page.state === "ready"),
  );
  const finished = catalog.pages.every((page) => page.state === "done");
  const renderFailure = (failure: SourceFailure) => (
    <div className="catalog-source-warning" key={failure.source}>
      <p role="alert">
        {sourceLabel(failure.source)}{" "}
        {failure.offset ? "下一页加载失败" : "资源目录暂时无法读取"}：
        {failure.message}
      </p>
      <button
        className="button"
        onClick={() => {
          const lane = lanes.find((item) => item.source === failure.source);
          if (lane?.state === "failed") void fetchPage(lane);
        }}
      >
        重试
      </button>
      {failure.source === "curseforge-v1" && (
        <a className="button" href="#settings?section=sources">
          CurseForge 设置
        </a>
      )}
    </div>
  );

  return (
    <>
      {failures.filter((entry) => entry.offset === 0).map(renderFailure)}
      {catalog && catalog.batches.length > 0 && (
        <ul
          className="catalog-list"
          aria-label={query ? "搜索结果" : `热门${label}`}
        >
          {catalog.batches.map((items) => (
            <ResourceBatch
              key={projectKey(items[0])}
              items={items}
              savedKeys={savedKeys}
              onOpen={onOpen}
              onSave={onSave}
            />
          ))}
        </ul>
      )}
      {finished && !catalog.batches.length && (
        <div className="catalog-state" role="status">
          <strong>没有找到{label}</strong>
          <p>
            {query || matching
              ? "换个名称，或清除筛选看看热门项目。"
              : "来源暂未返回项目，请稍后再试。"}
          </p>
          {(query || matching) && (
            <button className="button" onClick={onClear}>
              查看全部热门
            </button>
          )}
        </div>
      )}
      <div ref={end} className="catalog-page-end">
        {catalog.pages
          .filter((p) => p.state === "paused")
          .map((p) => (
            <button
              key={p.source}
              className="button"
              onClick={() => {
                const lane = lanes.find((l) => l.source === p.source);
                if (lane?.state === "paused") {
                  lane.emptyPages = 0;
                  void fetchPage(lane);
                }
              }}
            >
              继续查看 {sourceLabel(p.source)} 的结果
            </button>
          ))}
        {failures.filter((entry) => entry.offset > 0).map(renderFailure)}
        <p role="status">
          {pending &&
            (catalog.batches.length
              ? `正在加载更多${label}…`
              : `正在加载${label}…`)}
        </p>
      </div>
    </>
  );
}
