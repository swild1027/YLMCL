import { memo, useCallback } from "react";
import { BookmarkCheck, BookmarkPlus, ChevronRight } from "lucide-react";
import {
  categoryToWire,
  type ResourceProject,
  type ResourceSource,
} from "../lib/acquisition";
import {
  projectIdentity,
  useCatalogFeed,
  type SourcePage,
} from "../lib/useCatalogFeed";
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
type SourceFailure = SourcePage & { message: string };
const sources: ResourceSource[] = ["modrinth-v2", "curseforge-v1"];
export const projectKey = (item: ResourceProject) =>
  `${item.source_id}:${item.project_id}`;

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
        {saved ? (
          <BookmarkCheck size={17} aria-hidden="true" />
        ) : (
          <BookmarkPlus size={17} aria-hidden="true" />
        )}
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
  const load = useCallback(
    (lane: ResourceSource, offset: number) =>
      gateway.search({
        category: categoryToWire[category],
        source: lane,
        search: query,
        game_version: game,
        loader,
        page: { offset, limit: source === "all" ? 10 : 20 },
      }),
    [category, source, query, game, loader],
  );
  const { catalog, end, retry, pending, finished } = useCatalogFeed({
    sources: source === "all" ? sources : [source],
    load,
    keyOf: projectIdentity,
    browsing,
    paneSelector: ".center-pane",
    resetToTop: true,
    describeError: getErrorMessage,
  });

  const failures = catalog.pages.filter(
    (page): page is SourcePage & SourceFailure =>
      page.state === "failed" && page.message !== undefined,
  );
  const renderFailure = (failure: SourceFailure) => (
    <div className="catalog-source-warning" key={failure.source}>
      <p role="alert">
        {sourceLabel(failure.source)}{" "}
        {failure.offset ? "下一页加载失败" : "资源目录暂时无法读取"}：
        {failure.message}
      </p>
      <button className="button" onClick={() => retry(failure)}>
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
            <button key={p.source} className="button" onClick={() => retry(p)}>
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
