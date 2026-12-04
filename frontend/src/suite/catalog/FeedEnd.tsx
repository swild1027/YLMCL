import type { RefObject } from "react";
import { sourceLabel } from "../../lib/resourcePresentation";
import type { SourcePage } from "../../lib/useCatalogFeed";

export function FeedEnd({
  end,
  catalog,
  pending,
  retry,
  loadMore,
  noun,
}: {
  end: RefObject<HTMLDivElement | null>;
  catalog: { pages: SourcePage[]; batches: unknown[][] };
  pending: boolean;
  retry: (page: SourcePage) => void;
  loadMore: (page: SourcePage) => void;
  noun: string;
}) {
  const { pages } = catalog;
  const count = catalog.batches.reduce((n, batch) => n + batch.length, 0);
  const ready = pages.filter((p) => p.state === "ready" && p.offset > 0);
  const done = pages.every((p) => p.state === "done");
  const totals = pages
    .filter((p) => p.total !== undefined)
    .map(
      (p) =>
        (pages.length > 1 ? sourceLabel(p.source) : "来源匹配") +
        " " +
        p.total +
        " 项",
    );
  return (
    <div ref={end} className="catalog-feed-end">
      {count > 0 && (
        <span>
          已显示 {count} {noun === "发行文件" ? "份文件" : "个项目"}
          {totals.length ? " · " + totals.join(" / ") : ""}　
        </span>
      )}
      {pages.map((page) => {
        const provider = pages.length > 1 ? sourceLabel(page.source) + " " : "";
        if (page.state === "failed")
          return (
            <div key={page.source} className="catalog-feedback" role="alert">
              <span>
                {provider}
                {page.offset
                  ? "后续" + noun + "未能载入，已显示的内容仍保留"
                  : noun + "目录暂时无法读取"}
                ：{page.message}
              </span>
              <button onClick={() => retry(page)}>重试{provider.trim()}</button>
            </div>
          );
        if (page.state === "paused")
          return (
            <button key={page.source} onClick={() => retry(page)}>
              继续查找{provider}
              {noun}
            </button>
          );
        return null;
      })}
      {ready.length > 0 && (
        <button onClick={() => ready.forEach(loadMore)}>加载更多{noun}</button>
      )}
      <span role="status">
        {pending
          ? (count ? "正在加载更多" : "正在读取") + noun + "…"
          : done && count
            ? "当前筛选已到底"
            : ""}
      </span>
    </div>
  );
}
