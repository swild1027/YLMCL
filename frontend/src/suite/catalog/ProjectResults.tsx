import { catalogLanes } from "../../lib/downloadCenter";
import { rememberProjectArt } from "../../lib/projectArtwork";
import { reason } from "../contract";
import { memo, useCallback } from "react";
import { ChevronRight, Download } from "lucide-react";
import type { ResourceProject, ResourceSource } from "../../lib/acquisition";
import { useCatalogFeed, projectIdentity } from "../../lib/useCatalogFeed";
import {
  projectTags,
  downloadsLabel,
  sourceLabel,
} from "../../lib/resourcePresentation";
import type { PageContext } from "../contract";
import { Art, catalogSource, type Filters } from "./shared";
import { FeedEnd } from "./FeedEnd";

type Open = (project: ResourceProject, button: HTMLButtonElement) => void;
const Cards = memo(function Cards({
  items,
  open,
}: {
  items: ResourceProject[];
  open: Open;
}) {
  return (
    <>
      {items.map((p) => (
        <button
          className="catalog-card"
          data-project={p.project_id}
          key={p.source_id + ":" + p.project_id}
          onClick={(event) => open(p, event.currentTarget)}
        >
          <Art p={p} />
          <span className="catalog-card-copy">
            <strong>
              {p.localized_title || p.title}
              {p.localized_title && p.localized_title !== p.title && (
                <span className="catalog-original">{p.title}</span>
              )}
            </strong>
            <span className="catalog-summary">{p.summary || p.title}</span>
            <small className="project-taxonomy">{projectTags(p.categories).slice(0, 2).join(" · ")}</small>
          </span>
          <span className="operator-project-facts"><span>{sourceLabel(p.source_id)}</span>{p.downloads !== undefined && <small><Download size={13} aria-hidden="true" /> {downloadsLabel(p.downloads)}</small>}</span>
          <ChevronRight size={16} />
        </button>
      ))}
    </>
  );
});
export function ProjectResults({
  ctx,
  filters,
  browsing,
  open,
}: {
  ctx: PageContext;
  filters: Filters;
  browsing: boolean;
  open: Open;
}) {
  const load = useCallback(
    async (source: ResourceSource, offset: number) => {
      const category = filters.group === "data" ? "data_pack" : "mod";
      const result = await ctx.rpc("extensionSearch", {
        query: {
          source,
          category,
          search: filters.term,
          loader: filters.loader,
          game_version: filters.game || undefined,
          page: { offset, limit: catalogSource(filters) === "all" ? 6 : 12 },
        },
      });
      rememberProjectArt(category, result.items);
      return result;
    },
    [ctx, filters],
  );
  const feed = useCatalogFeed({
    sources: catalogLanes(catalogSource(filters)),
    keyOf: projectIdentity,
    load,
    browsing,
    paneSelector: "main",
    describeError: reason,
  });
  return (
    <>
      <div className="catalog-grid catalog-project-list">
        {feed.catalog.batches.map((batch) => (
          <Cards
            key={batch[0].source_id + ":" + batch[0].project_id}
            items={batch}
            open={open}
          />
        ))}
      </div>
      {feed.finished && !feed.catalog.batches.length && (
        <p className="catalog-feedback">
          当前条件没有匹配项目。可换个关键词，或清空游戏版本后搜索。
        </p>
      )}
      <FeedEnd {...feed} noun="资源" />
    </>
  );
}
