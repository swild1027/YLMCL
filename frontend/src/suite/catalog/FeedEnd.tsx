import type { RefObject } from "react";
import type { SourcePage } from "../../lib/useCatalogFeed";

export function FeedEnd({
  end,
  catalog,
  pending,
  retry,
  noun,
}: {
  end: RefObject<HTMLDivElement | null>;
  catalog: { pages: SourcePage[]; batches: unknown[][] };
  pending: boolean;
  retry: (page: SourcePage) => void;
  noun: string;
}) {
  const page = catalog.pages[0];
  return (
    <div ref={end} className="catalog-feed-end">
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
      ) : (
        <span role="status">
          {pending
            ? catalog.batches.length
              ? "正在加载更多" + noun + "…"
              : "正在读取" + noun + "…"
            : page.state === "done" && catalog.batches.length
              ? "已显示全部" + noun
              : ""}
        </span>
      )}
    </div>
  );
}
