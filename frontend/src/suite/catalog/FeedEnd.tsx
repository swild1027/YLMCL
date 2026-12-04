import type { RefObject } from "react";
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
  const page = catalog.pages[0];
  const count = catalog.batches.reduce((n, batch) => n + batch.length, 0);
  return (
    <div ref={end} className="catalog-feed-end">
      {count > 0 && (
        <span>
          已显示 {count} {noun === "资源" ? "个项目" : "份文件"}
          {page.total !== undefined ? ` · 来源匹配 ${page.total} 项` : ""}　
        </span>
      )}
      {page.state === "failed" ? (
        <div className="catalog-feedback" role="alert">
          <span>
            {page.offset
              ? "后续" + noun + "未能载入，已显示的内容仍保留"
              : noun + "目录暂时无法读取"}
            ：{page.message}
          </span>
          <button onClick={() => retry(page)}>重试</button>
        </div>
      ) : page.state === "paused" ? (
        <button onClick={() => retry(page)}>继续查找{noun}</button>
      ) : page.state === "ready" && page.offset > 0 ? (
        <button onClick={() => loadMore(page)}>加载更多{noun}</button>
      ) : (
        <span role="status">
          {pending
            ? catalog.batches.length
              ? "正在加载更多" + noun + "…"
              : "正在读取" + noun + "…"
            : page.state === "done" && catalog.batches.length
              ? "当前筛选已到底"
              : ""}
        </span>
      )}
    </div>
  );
}
