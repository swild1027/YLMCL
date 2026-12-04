import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type { PageInfo, ResourceProject, ResourceSource } from "./acquisition";

type Cursor = { source: ResourceSource; offset: number };
export type SourcePage = Cursor & {
  state: "ready" | "loading" | "failed" | "done" | "paused";
  emptyPages: number;
  total?: number;
  message?: string;
};
type Reply<T> = { items: T[]; page: PageInfo; title?: string };
type FeedPage<T> = Reply<T> & { source: ResourceSource };
type Catalog<T> = { batches: T[][]; pages: SourcePage[]; title?: string };
type KeyOf<T> = (item: T, source: ResourceSource) => string;

export function projectIdentity(item: ResourceProject, source: ResourceSource) {
  if (item.source_id !== source || !item.project_id)
    throw Error("资源条目与请求的来源不一致");
  return item.project_id;
}
function mergeBatch<T>(
  pages: FeedPage<T>[],
  seen: Record<ResourceSource, Set<string>>,
  keyOf: KeyOf<T>,
) {
  const items: T[] = [];
  const length = Math.max(0, ...pages.map((p) => p.items.length));
  for (let rank = 0; rank < length; rank++) {
    for (const page of pages) {
      const item = page.items[rank];
      if (!item) continue;
      const key = keyOf(item, page.source);
      if (!seen[page.source].has(key)) {
        seen[page.source].add(key);
        items.push(item);
      }
    }
  }
  return items;
}

// Mount one feed per set of query criteria. Consumers own the scroll pane and presentation.
export function useCatalogFeed<T>({
  sources,
  load,
  keyOf,
  browsing,
  paneSelector,
  describeError,
  resetToTop = false,
  autoAppend = true,
}: {
  sources: readonly ResourceSource[];
  load: (source: ResourceSource, offset: number) => Promise<Reply<T>>;
  keyOf: KeyOf<T>;
  browsing: boolean;
  paneSelector: string;
  describeError: (error: unknown) => string;
  resetToTop?: boolean;
  autoAppend?: boolean;
}) {
  // The parent keys a query by its criteria. An old response can only see its own lanes.
  const [lanes] = useState<SourcePage[]>(() =>
    sources.map((source) => ({
      source,
      offset: 0,
      state: "ready",
      emptyPages: 0,
    })),
  );
  const [catalog, setCatalog] = useState<Catalog<T>>({
    batches: [],
    pages: lanes.map((lane) => ({ ...lane })),
  });
  const [seen] = useState<Record<ResourceSource, Set<string>>>(() => ({
    "modrinth-v2": new Set(),
    "curseforge-v1": new Set(),
  }));
  const received = useRef(new Map<ResourceSource, FeedPage<T>>());
  const end = useRef<HTMLDivElement>(null);
  const frame = useRef(0);
  const mixTimer = useRef(0);
  const mixBudgetMs = 250;
  const live = useRef(false);
  const latency = useRef(250);
  const speed = useRef(0);
  const schedulePaint = useCallback(() => {
    if (frame.current) return;
    const publish = () => {
      if (!live.current) return;
      window.clearTimeout(mixTimer.current);
      mixTimer.current = 0;
      const pages = lanes.flatMap(
        (lane) => received.current.get(lane.source) ?? [],
      );
      received.current.clear();
      const items = mergeBatch(pages, seen, keyOf);
      const snapshot = lanes.map((lane) => ({ ...lane }));
      setCatalog((old) => ({
        pages: snapshot,
        title: pages[0]?.title ?? old.title,
        batches: items.length ? [...old.batches, items] : old.batches,
      }));
    };
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      // Give concurrent pages a short rendezvous, not a barrier: round-robin
      // by within-source rank, but never block indefinitely or move older rows.
      if (received.current.size && lanes.some(l => l.state === "loading")) {
        if (!mixTimer.current) mixTimer.current = window.setTimeout(publish, mixBudgetMs);
      } else {
        publish();
      }
    });
  }, [lanes, seen, keyOf]);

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
        const result = await load(lane.source, offset);
        if (!live.current) return;
        const { page } = result;
        if (
          page.offset !== offset ||
          !Number.isSafeInteger(page.limit) ||
          page.limit <= 0
        )
          throw new Error("资源来源返回了无效的分页位置");
        const keys = result.items.map((item) => keyOf(item, lane.source));
        lane.emptyPages = keys.every((key) => seen[lane.source].has(key))
          ? lane.emptyPages + 1
          : 0;
        latency.current = Math.min(
          1800,
          Math.max(100, performance.now() - start),
        );
        received.current.set(lane.source, { ...result, source: lane.source });
        lane.offset = offset + page.limit;
        lane.total = page.total;
        lane.state = !page.has_more
          ? "done"
          : lane.emptyPages >= 2
            ? "paused"
            : "ready";
      } catch (cause) {
        if (!live.current) return;
        lane.state = "failed";
        lane.message = describeError(cause);
      }
      schedulePaint();
    },
    [load, keyOf, schedulePaint, seen, describeError],
  );

  useLayoutEffect(() => {
    live.current = true;
    if (resetToTop) end.current?.closest(paneSelector)?.scrollTo(0, 0);
    return () => {
      live.current = false;
      window.clearTimeout(mixTimer.current);
      mixTimer.current = 0;
      cancelAnimationFrame(frame.current);
      frame.current = 0;
    };
  }, [paneSelector, resetToTop]);

  useEffect(() => {
    const marker = end.current;
    const pane = marker?.closest<HTMLElement>(paneSelector);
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
          (lane.offset === 0 || (autoAppend && distance <= lead))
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
  }, [catalog, lanes, browsing, fetchPage, paneSelector, autoAppend]);

  function retry(page: SourcePage) {
    const lane = lanes.find((l) => l.source === page.source);
    if (lane && (lane.state === "failed" || lane.state === "paused")) {
      lane.emptyPages = 0;
      void fetchPage(lane);
    }
  }
  function loadMore(page: SourcePage) {
    const lane = lanes.find((l) => l.source === page.source);
    if (lane?.state === "ready" && lane.offset === page.offset) void fetchPage(lane);
  }
  const pending = catalog.pages.some(
    (p) => p.state === "loading" || (p.state === "ready" && p.offset === 0),
  );
  const finished = catalog.pages.every((p) => p.state === "done");
  return { catalog, end, retry, loadMore, pending, finished };
}
