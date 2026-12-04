import { useCallback } from "react";
import { createRoot } from "react-dom/client";
import { catalogLanes, type CatalogSource } from "../../lib/downloadCenter";
import type {
  ResourceProject,
  ResourceQuery,
  ResourceQueryResult,
  ResourceSource,
} from "../../lib/acquisition";
import { projectIdentity, useCatalogFeed } from "../../lib/useCatalogFeed";
import { sourceLabel } from "../../lib/resourcePresentation";
import { reason } from "../contract";
import { FeedEnd } from "./FeedEnd";

type Props = {
  source: CatalogSource;
  term: string;
  search: (query: ResourceQuery) => Promise<ResourceQueryResult>;
  open: (project: ResourceProject) => void;
};

function PackProjects({ source, term, search, open }: Props) {
  const load = useCallback(
    (lane: ResourceSource, offset: number) =>
      search({
        source: lane,
        category: "modpack",
        search: term,
        page: { offset, limit: source === "all" ? 9 : 18 },
      }),
    [source, term, search],
  );
  const feed = useCatalogFeed({
    sources: catalogLanes(source),
    keyOf: projectIdentity,
    load,
    browsing: true,
    paneSelector: "main",
    autoAppend: false,
    describeError: reason,
  });
  return (
    <>
      {feed.catalog.batches.flatMap((batch) =>
        batch.map((p) => (
          <div className="catalog-row" key={p.source_id + ":" + p.project_id}>
            <div>
              <strong>{p.localized_title || p.title}</strong>
              <small>
                {sourceLabel(p.source_id)} · {p.summary}
              </small>
            </div>
            <button onClick={() => open(p)}>选择版本</button>
          </div>
        )),
      )}
      {feed.finished && !feed.catalog.batches.length && (
        <p>没有找到匹配的整合包。</p>
      )}
      <FeedEnd {...feed} noun="整合包" />
    </>
  );
}

export function mountPackProjects(where: HTMLElement, props: Props) {
  const root = createRoot(where);
  root.render(<PackProjects {...props} />);
  return () => root.unmount();
}
