import { useState } from "react";
import { Box, Clock3, Download, Globe, Layers } from "lucide-react";
import type { ResourceProject } from "../lib/acquisition";
import {
  dateLabel,
  downloadsLabel,
  gameVersions,
  isReleaseGameVersion,
  projectTags,
  sourceLabel,
} from "../lib/resourcePresentation";

export function ProjectCover({ project }: { project: ResourceProject }) {
  const [state, setState] = useState<"loading" | "loaded" | "missing">(
    "loading",
  );
  return (
    <span className="project-cover">
      {state !== "loaded" && <Box size={21} aria-hidden="true" />}
      {project.icon_url && state !== "missing" && (
        <img
          src={project.icon_url}
          alt=""
          loading="lazy"
          decoding="async"
          onLoad={() => setState("loaded")}
          onError={() => setState("missing")}
        />
      )}
    </span>
  );
}

export function ProjectTitle({ project }: { project: ResourceProject }) {
  const translation = project.localized_title;
  return (
    <span className="project-title">
      <span>{translation || project.title}</span>
      {translation && translation !== project.title && (
        <small>{project.title}</small>
      )}
    </span>
  );
}

export function ProjectTags({ project }: { project: ResourceProject }) {
  const tags = projectTags(project.categories);
  if (!tags.length) return null;
  return (
    <span className="project-tags">
      <span className="sr-only">特点 </span>
      {tags.map((tag) => <span className="project-tag" key={tag}>{tag}</span>)}
    </span>
  );
}

export function ProjectMetrics({ project }: { project: ResourceProject }) {
  const versions = gameVersions(project.game_versions);
  const releases = versions.filter(isReleaseGameVersion);
  const range = releases.length ? releases : versions;
  const versionsLabel =
    range.length > 1 ? `${range.at(-1)} – ${range[0]}` : (range[0] ?? "—");
  return (
    <span className="project-metrics">
      <span
        title={
          versions.length
            ? `适用版本：${versions.join("、")}`
            : "适用版本未公布"
        }
      >
        <Layers size={14} aria-hidden="true" />
        <span>
          <span className="sr-only">适用版本 </span>
          {versionsLabel}
        </span>
      </span>
      <span
        title={
          project.downloads === undefined
            ? "下载量未公布"
            : `${project.downloads.toLocaleString("zh-CN")} 次下载`
        }
      >
        <Download size={14} aria-hidden="true" />
        <span>
          <span className="sr-only">下载量 </span>
          {downloadsLabel(project.downloads)}
        </span>
      </span>
      <span
        title={
          project.updated_at
            ? `更新于 ${new Date(project.updated_at).toLocaleString("zh-CN")}`
            : "更新时间未公布"
        }
      >
        <Clock3 size={14} aria-hidden="true" />
        <span>
          <span className="sr-only">更新时间 </span>
          {dateLabel(project.updated_at)}
        </span>
      </span>
      <span title="资源来源">
        <Globe size={14} aria-hidden="true" />
        <span>{sourceLabel(project.source_id)}</span>
      </span>
    </span>
  );
}
